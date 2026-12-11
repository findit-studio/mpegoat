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
 * converted on the way. */
#include <libavformat/avformat.h>
#include <libavutil/replaygain.h>
#include <stdio.h>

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

int main(int argc, char **argv) {
  av_log_set_level(AV_LOG_QUIET);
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
