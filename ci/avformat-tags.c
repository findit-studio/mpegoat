/* What libavformat's API hands an application of each file named, once
 * `avformat_open_input` has opened it: the reader the laws call FFmpeg
 * (`Reader::Ffmpeg`). Not FFprobe's printing of it, which prints no
 * attached picture's bytes and none of a replay gain's values
 * (`print_pkt_side_data`, `fftools/ffprobe.c` in FFmpeg 9.0.1).
 *
 * ci/tools.sh builds it against the static libraries it builds, as
 * `avformat-tags`. For each file, one line of JSON:
 *
 *   {"open": n,
 *    "metadata": [[key, value], ...],
 *    "chapters": [{"start": n, "end": n, "num": n, "den": n,
 *                  "metadata": [[key, value], ...]}],
 *    "streams": [{"attached": 0 | 1, "codec": [bytes],
 *                 "metadata": [[key, value], ...],
 *                 "picture": [bytes],
 *                 "replaygain": null | {"track_gain": n, "track_peak": n,
 *                                       "album_gain": n, "album_peak": n}}]}
 *
 * `open` is what `avformat_open_input` answers: zero, or an error below
 * it, of a file it opens nothing of — whose lists are then empty. The
 * metadata is the file's, a chapter's or a stream's dictionary, in its
 * order; `picture` is an attached picture's packet (`attached_pic`),
 * empty of any other stream; `replaygain` the `AVReplayGain` of the
 * stream's coded side data (`AV_PKT_DATA_REPLAYGAIN`), as the API states
 * it — a gain in hundred-thousandths of a decibel, `INT32_MIN` where
 * unknown, a peak in hundred-thousandths of full scale, zero where
 * unknown. Strings and data as numbers of their bytes, so no text is
 * converted on the way.
 *
 * `avformat-tags --seek fast|default SAMPLE FILE REFERENCE` seeks as an
 * application does, and finds where it landed. It decodes REFERENCE
 * whole (`avcodec_send_packet`, `avcodec_receive_frame`); opens FILE, with
 * `AVFMT_FLAG_FAST_SEEK` where "fast", finds its stream's parameters
 * (`avformat_find_stream_info`), seeks its first stream to SAMPLE, in
 * samples (`av_seek_frame`, `AVSEEK_FLAG_BACKWARD`), and decodes
 * sixty-four frames after it — over a second of audio, so that a frame
 * of it stands at one place only even where a test signal is silent or
 * repeats for a second. One line of JSON:
 *
 *   {"seek": n, "frames": [[pts, samples, found, matches], ...]}
 *
 * `seek` is what `av_seek_frame` answered; of each frame decoded, the
 * time FFmpeg hands over with it, in samples (`pts`), its samples, the
 * first sample of REFERENCE's decoded audio at which the frame's audio —
 * every sample of every channel, as the decoder's floats — stands whole
 * (`found`, -1 where nowhere), and at how many samples it does.
 *
 * `avformat-tags --read path|pipe FILE...` reads each file as an
 * application reads a stream: by its path, the name it is opened by —
 * so by its extension, where it has one — or over a pipe a child writes
 * the file into (`pipe:N`), where FFmpeg knows no name and no length.
 * It probes the input as `avformat_open_input` does
 * (`av_probe_input_buffer2`, on an input of its own); then opens it
 * afresh, finds its stream's parameters and decodes its first stream
 * whole. For each file, one line of JSON:
 *
 *   {"score": n, "probed": [bytes], "open": n, "format": [bytes],
 *    "duration": n, "frames": [[samples, digest], ...]}
 *
 * `score` is what the probe answered: the score of the format it picked,
 * or an error below zero where it picked none; `probed` that format's
 * name. `open` is what `avformat_open_input` answered, and `format` the
 * name of the format it opened; `duration` the stream's duration as
 * FFmpeg hands it over, in samples, -1 where it states none; and of each
 * frame decoded, its samples of each channel and the 64-bit FNV-1a of
 * their bytes, the decoder's floats, the channels interleaved. */
#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/replaygain.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/wait.h>
#include <unistd.h>

static void bytes(const unsigned char *p, size_t n) {
  putchar('[');
  for (size_t i = 0; i < n; ++i)
    printf(i ? ",%u" : "%u", p[i]);
  putchar(']');
}

static void string(const char *s) {
  bytes((const unsigned char *)s, strlen(s));
}

static void dictionary(const AVDictionary *d) {
  const AVDictionaryEntry *e = NULL;
  int first = 1;
  putchar('[');
  while ((e = av_dict_iterate(d, e))) {
    printf(first ? "[" : ",[");
    first = 0;
    string(e->key);
    putchar(',');
    string(e->value);
    putchar(']');
  }
  putchar(']');
}

/* The first stream of `path`, opened with `flags`, its decoder ready. */
static int opened(const char *path, int flags, AVFormatContext **f, AVCodecContext **c) {
  *f = avformat_alloc_context();
  if (!*f)
    return 0;
  (*f)->flags |= flags;
  if (avformat_open_input(f, path, NULL, NULL) < 0)
    return 0;
  if (avformat_find_stream_info(*f, NULL) < 0 || (*f)->nb_streams < 1)
    return 0;
  const AVCodec *codec = avcodec_find_decoder((*f)->streams[0]->codecpar->codec_id);
  *c = avcodec_alloc_context3(codec);
  if (!codec || !*c || avcodec_parameters_to_context(*c, (*f)->streams[0]->codecpar) < 0 ||
      avcodec_open2(*c, codec, NULL) < 0)
    return 0;
  return 1;
}

/* A frame's samples as floats, the channels interleaved, into `out` from
 * `at`, grown as needed: the count after them. Layer III's decoder gives
 * floats, planar or not; layer I's and II's 16-bit samples, which are
 * taken to floats of a 32768th each. */
static size_t interleaved(const AVFrame *fr, float **out, size_t *room, size_t at) {
  int channels = fr->ch_layout.nb_channels;
  size_t need = at + (size_t)fr->nb_samples * channels;
  if (need > *room) {
    *room = need * 2;
    *out = realloc(*out, *room * sizeof **out);
  }
  int planar = av_sample_fmt_is_planar(fr->format);
  for (int i = 0; i < fr->nb_samples; ++i)
    for (int ch = 0; ch < channels; ++ch) {
      const uint8_t *plane = fr->extended_data[planar ? ch : 0];
      size_t n = planar ? (size_t)i : (size_t)i * channels + ch;
      float sample;
      switch (av_get_packed_sample_fmt(fr->format)) {
      case AV_SAMPLE_FMT_S16:
        sample = ((const int16_t *)plane)[n] / 32768.0f;
        break;
      case AV_SAMPLE_FMT_FLT:
        sample = ((const float *)plane)[n];
        break;
      default:
        fprintf(stderr, "a sample format of no case: %d\n", fr->format);
        exit(2);
      }
      (*out)[at + (size_t)i * channels + ch] = sample;
    }
  return need;
}

/* `--seek`, as above. */
static int sought(int fast, long long target, const char *path, const char *reference) {
  AVFormatContext *f = NULL;
  AVCodecContext *c = NULL;
  AVPacket *pkt = av_packet_alloc();
  AVFrame *fr = av_frame_alloc();
  float *ref = NULL, *got = NULL;
  size_t ref_len = 0, ref_room = 0, got_room = 0;
  if (!pkt || !fr || !opened(reference, 0, &f, &c))
    return 0;
  int channels = c->ch_layout.nb_channels;
  while (av_read_frame(f, pkt) >= 0) {
    if (pkt->stream_index == 0 && avcodec_send_packet(c, pkt) >= 0)
      while (avcodec_receive_frame(c, fr) >= 0)
        ref_len = interleaved(fr, &ref, &ref_room, ref_len);
    av_packet_unref(pkt);
  }
  avcodec_send_packet(c, NULL);
  while (avcodec_receive_frame(c, fr) >= 0)
    ref_len = interleaved(fr, &ref, &ref_room, ref_len);
  avcodec_free_context(&c);
  avformat_close_input(&f);

  if (!opened(path, fast ? AVFMT_FLAG_FAST_SEEK : 0, &f, &c))
    return 0;
  AVStream *st = f->streams[0];
  AVRational samples = {1, c->sample_rate};
  int ret = av_seek_frame(f, 0, av_rescale_q(target, samples, st->time_base), AVSEEK_FLAG_BACKWARD);
  avcodec_flush_buffers(c);
  printf("{\"seek\":%d,\"frames\":[", ret);
  int n = 0;
  while (n < 64 && av_read_frame(f, pkt) >= 0) {
    if (pkt->stream_index == 0 && avcodec_send_packet(c, pkt) >= 0)
      while (n < 64 && avcodec_receive_frame(c, fr) >= 0) {
        size_t len = interleaved(fr, &got, &got_room, 0);
        long long found = -1, matches = 0;
        for (size_t at = 0; len && at + len <= ref_len; at += channels)
          if (!memcmp(ref + at, got, len * sizeof *got)) {
            if (found < 0)
              found = (long long)(at / channels);
            ++matches;
          }
        printf(n ? ",[%lld,%d,%lld,%lld]" : "[%lld,%d,%lld,%lld]",
               fr->pts == AV_NOPTS_VALUE ? -1LL : (long long)av_rescale_q(fr->pts, st->time_base, samples),
               fr->nb_samples, found, matches);
        ++n;
      }
    av_packet_unref(pkt);
  }
  printf("]}\n");
  free(ref);
  free(got);
  av_frame_free(&fr);
  av_packet_free(&pkt);
  avcodec_free_context(&c);
  avformat_close_input(&f);
  return 1;
}

/* The read end of a pipe a child writes `path` into, its name `pipe:N`
 * in `url`: -1 where there is none. */
static int piped(const char *path, pid_t *child, char *url, size_t room) {
  int fd[2];
  if (pipe(fd))
    return -1;
  *child = fork();
  if (*child < 0)
    return -1;
  if (*child == 0) {
    close(fd[0]);
    FILE *f = fopen(path, "rb");
    unsigned char b[4096];
    size_t n;
    while (f && (n = fread(b, 1, sizeof b, f)) > 0)
      if (write(fd[1], b, n) < 0)
        break;
    _exit(0);
  }
  close(fd[1]);
  snprintf(url, room, "pipe:%d", fd[0]);
  return fd[0];
}

static void reaped(int fd, pid_t child) {
  if (fd >= 0)
    close(fd);
  if (child > 0) {
    kill(child, SIGKILL);
    waitpid(child, NULL, 0);
  }
}

/* `--read`, as above: `path` by its path where `pipe` is 0. */
static void read_as_stream(const char *path, int pipe) {
  char url[32];
  pid_t child = -1;
  int fd = -1;
  const char *name = path;
  if (pipe) {
    fd = piped(path, &child, url, sizeof url);
    name = url;
  }
  /* The probe, on an input of its own. */
  AVIOContext *pb = NULL;
  const AVInputFormat *fmt = NULL;
  int score = avio_open(&pb, name, AVIO_FLAG_READ);
  if (score >= 0)
    score = av_probe_input_buffer2(pb, &fmt, name, NULL, 0, 0);
  avio_closep(&pb);
  reaped(fd, child);
  printf("{\"score\":%d,\"probed\":", score);
  string(fmt ? fmt->name : "");

  /* The input opened afresh, and decoded whole. */
  if (pipe) {
    fd = piped(path, &child, url, sizeof url);
    name = url;
  }
  AVFormatContext *f = avformat_alloc_context();
  AVCodecContext *c = NULL;
  AVPacket *pkt = av_packet_alloc();
  AVFrame *fr = av_frame_alloc();
  int ret = avformat_open_input(&f, name, NULL, NULL);
  long long duration = -1;
  int decoded = 0, listed = 0;
  float *got = NULL;
  size_t room = 0;
  printf(",\"open\":%d,\"format\":", ret);
  string(ret >= 0 ? f->iformat->name : "");
  if (ret >= 0 && avformat_find_stream_info(f, NULL) >= 0 && f->nb_streams > 0) {
    AVStream *st = f->streams[0];
    const AVCodec *codec = avcodec_find_decoder(st->codecpar->codec_id);
    c = codec ? avcodec_alloc_context3(codec) : NULL;
    if (c && avcodec_parameters_to_context(c, st->codecpar) >= 0 && avcodec_open2(c, codec, NULL) >= 0) {
      if (st->duration != AV_NOPTS_VALUE && c->sample_rate > 0)
        duration = av_rescale_q(st->duration, st->time_base, (AVRational){1, c->sample_rate});
      printf(",\"duration\":%lld,\"frames\":[", duration);
      listed = 1;
      int more = 1;
      while (more) {
        more = av_read_frame(f, pkt) >= 0;
        if (more && pkt->stream_index != 0) {
          av_packet_unref(pkt);
          continue;
        }
        if (avcodec_send_packet(c, more ? pkt : NULL) >= 0)
          while (avcodec_receive_frame(c, fr) >= 0) {
            size_t len = interleaved(fr, &got, &room, 0);
            const unsigned char *b = (const unsigned char *)got;
            uint64_t digest = 0xcbf29ce484222325ULL;
            for (size_t i = 0; i < len * sizeof *got; ++i)
              digest = (digest ^ b[i]) * 0x100000001b3ULL;
            printf(decoded++ ? ",[%d,%llu]" : "[%d,%llu]", fr->nb_samples,
                   (unsigned long long)digest);
          }
        if (more)
          av_packet_unref(pkt);
      }
      printf("]}\n");
    }
  }
  if (!listed)
    printf(",\"duration\":-1,\"frames\":[]}\n");
  fflush(stdout);
  free(got);
  av_frame_free(&fr);
  av_packet_free(&pkt);
  avcodec_free_context(&c);
  avformat_close_input(&f);
  reaped(fd, child);
}

int main(int argc, char **argv) {
  av_log_set_level(AV_LOG_QUIET);
  if (argc == 6 && !strcmp(argv[1], "--seek"))
    return sought(!strcmp(argv[2], "fast"), atoll(argv[3]), argv[4], argv[5]) ? 0 : 1;
  if (argc >= 3 && !strcmp(argv[1], "--read")) {
    int pipe = !strcmp(argv[2], "pipe");
    for (int a = 3; a < argc; ++a)
      read_as_stream(argv[a], pipe);
    return 0;
  }
  for (int a = 1; a < argc; ++a) {
    AVFormatContext *f = NULL;
    int ret = avformat_open_input(&f, argv[a], NULL, NULL);
    printf("{\"open\":%d,\"metadata\":", ret);
    if (ret < 0) {
      printf("[],\"chapters\":[],\"streams\":[]}\n");
      continue;
    }
    dictionary(f->metadata);
    printf(",\"chapters\":[");
    for (unsigned i = 0; i < f->nb_chapters; ++i) {
      const AVChapter *c = f->chapters[i];
      printf(i ? ",{" : "{");
      printf("\"start\":%lld,\"end\":%lld,\"num\":%d,\"den\":%d,\"metadata\":",
             (long long)c->start, (long long)c->end, c->time_base.num,
             c->time_base.den);
      dictionary(c->metadata);
      putchar('}');
    }
    printf("],\"streams\":[");
    for (unsigned i = 0; i < f->nb_streams; ++i) {
      const AVStream *s = f->streams[i];
      int attached = !!(s->disposition & AV_DISPOSITION_ATTACHED_PIC);
      printf(i ? ",{\"attached\":%d,\"codec\":" : "{\"attached\":%d,\"codec\":", attached);
      string(avcodec_get_name(s->codecpar->codec_id));
      printf(",\"metadata\":");
      dictionary(s->metadata);
      printf(",\"picture\":");
      if (attached)
        bytes(s->attached_pic.data, (size_t)s->attached_pic.size);
      else
        bytes(NULL, 0);
      printf(",\"replaygain\":");
      const AVPacketSideData *sd =
          av_packet_side_data_get(s->codecpar->coded_side_data,
                                  s->codecpar->nb_coded_side_data, AV_PKT_DATA_REPLAYGAIN);
      if (sd && sd->size >= sizeof(AVReplayGain)) {
        const AVReplayGain *g = (const AVReplayGain *)sd->data;
        printf("{\"track_gain\":%d,\"track_peak\":%u,\"album_gain\":%d,\"album_peak\":%u}",
               (int)g->track_gain, (unsigned)g->track_peak, (int)g->album_gain,
               (unsigned)g->album_peak);
      } else
        printf("null");
      putchar('}');
    }
    printf("]}\n");
    avformat_close_input(&f);
  }
  return 0;
}
