/* The tags libmpg123's API hands an application, of each file named: the
 * reader the laws call mpg123 (`Reader::Mpg123`). Not the `mpg123`
 * program's display of them (`-t`, `--long-tag`), which rewrites the text
 * by the locale and by whether its output is a terminal (`check_locale`,
 * `utf8outstr`, `src/local.c` in mpg123 1.34.1).
 *
 * ci/tools.sh builds it against the libmpg123 it builds, statically, as
 * `mpg123-tags`. For each file, one line of JSON:
 *
 *   {"end": n, "pcm": n, "length": [open, scanned | null, decoded],
 *    "frames": [[offset, fresh, length, bytes, digest], ...],
 *    "v1": null | {"title": [bytes], "artist": [...], "album": [...],
 *                  "year": [...], "comment": [...], "genre": n},
 *    "v2": null | {"version": n,
 *                  "title": null | [bytes], "artist", "album", "year",
 *                  "genre", "comment": likewise,
 *                  "text": [{"id": [bytes], "text": [bytes]}],
 *                  "extra": [{"description": [bytes], "text": [bytes]}],
 *                  "picture": [{"type": n, "description": [bytes],
 *                               "mime": [bytes], "data": [bytes]}]}}
 *
 * The ID3v1 fields are the tag's bytes as the library holds them, each
 * of its whole width; the ID3v2 tag's `version` its major version, 3 or
 * 4; the ID3v2 ones — the six it links, each text frame
 * by its identifier, and each `TXXX` — are the UTF-8 it converts the text
 * to, the values of a list separated by zeros (`mpg123_string`'s `fill`
 * counts a closing zero, which is left out). The pictures it holds where
 * asked to (`MPG123_PICTURE`): each one's type, its description as UTF-8,
 * its MIME type and its data. Bytes as numbers, so no text is converted
 * on the way.
 *
 * The file is decoded first, as an application that plays it does —
 * through the format changes `mpg123_read` announces (`MPG123_NEW_FORMAT`,
 * on the first frame and wherever the stream changes), to what ends it:
 * `end` is that code, `MPG123_DONE` (-12) where the track ended, and
 * `pcm` the bytes decoded. The tags are those the library has read by
 * then: of a tag after the first audio, only once decoding has passed
 * it.
 *
 * `length` is the track's length in samples as `mpg123_length64` states
 * it, of a handle as an application opens it, at three points: once
 * opened and its format known (`mpg123_open`, `mpg123_getformat`) —
 * of a stream with no Info frame read, libmpg123's guess by the file's
 * size and the first frame's (`mpg123.h`: "It will guess based on file
 * size if neither Info frame nor scan data are present"); after
 * `mpg123_scan` of a handle of its own, which stores "an accurate length
 * value", or null where it refuses; and after the decoding above.
 *
 * `frames` is the file decoded again, a frame at a time
 * (`mpg123_decode_frame64`), of a handle of its own, gapless decoding
 * off: each frame the library decodes, by the offset in the file it
 * read the frame at (`mpg123_framepos64`), whether it decoded the frame
 * of a fresh decoder (`MPG123_FRESH_DECODER`, 1 or 0) — the first
 * frame's always, a later one's where the library lost the stream and
 * found it anew — the bytes it took the frame to be, its header's among
 * them (`mpg123_info2`'s `framesize`), or -1 where it does not say, and
 * the frame's audio: its bytes, 16-bit, the channels interleaved, and
 * their 64-bit FNV-1a digest. A file read right is its frames at their
 * offsets, a fresh decoder at the first alone; a frame taken whole, at
 * its own length.
 *
 * `mpg123-tags --stream FILE...` reads each file instead as an
 * application reads a stream, two ways, of the library's default flags
 * — warnings to the standard error, as they print — but gapless decoding
 * off, a frame at a time as `frames` above: by its path
 * (`mpg123_open`); and fed (`mpg123_open_feed`, `mpg123_feed`), 4096
 * bytes at a time, as it asks for more. For each file, one line of JSON:
 *
 *   {"path": read, "feed": read}
 *
 * each read being {"open": n, "end": n, "pcm": n, "length": [known, end],
 * "vbr": n, "abr": n, "frames": [...]}: what opening answered; the code decoding
 * ended on — `MPG123_DONE` (-12) at the track's end, `MPG123_NEED_MORE`
 * (-10) where the feed is spent; the bytes of audio; `mpg123_length64`
 * once the format is known (`MPG123_NEW_FORMAT`, or -1 where it never is)
 * and once decoding ended; the kind of bit rate `mpg123_info2` states
 * once decoding ended (`vbr`: `MPG123_CBR` 0, `MPG123_VBR` 1, `MPG123_ABR`
 * 2), or -1 where it states none, and the average rate it was set to, in
 * kbit/s (`abr_rate`), zero where it states none; and the frames, as
 * `frames` above.
 *
 * `mpg123-tags --open FILE...` reads each file by its path as an
 * application that plays it does, of the library's default flags, gapless
 * decoding among them, and writes the audio it is handed, 16-bit, the
 * channels interleaved, to the file's name with `.mpg123` after it. For
 * each file, one line of JSON:
 *
 *   {"open": n, "length": n, "vbr": n, "abr": n, "end": n, "channels": n,
 *    "pcm": n}
 *
 * what opening answered; `mpg123_length64` once the format is known and
 * before anything is decoded, which an application shows as the track's
 * length; the kind of bit rate `mpg123_info2` states there, and the
 * average rate it was set to, in kbit/s (`abr_rate`), zero where it states
 * none; the code decoding ended on; the channels; and the bytes of
 * audio. */
#include <mpg123.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static void bytes(const unsigned char *p, size_t n) {
  putchar('[');
  for (size_t i = 0; i < n; ++i)
    printf(i ? ",%u" : "%u", p[i]);
  putchar(']');
}

static void string(const mpg123_string *s) {
  if (!s) {
    printf("null");
    return;
  }
  bytes((const unsigned char *)s->p, s->fill ? s->fill - 1 : 0);
}

static void field(const char *name, const char *p, size_t n, int first) {
  printf(first ? "\"%s\":" : ",\"%s\":", name);
  bytes((const unsigned char *)p, n);
}

/* A handle of `path`, as an application opens it, or NULL. */
static mpg123_handle *opened(const char *path) {
  int err;
  mpg123_handle *mh = mpg123_new(NULL, &err);
  if (!mh)
    return NULL;
  mpg123_param(mh, MPG123_ADD_FLAGS, MPG123_QUIET, 0);
  if (mpg123_open(mh, path) != MPG123_OK) {
    fprintf(stderr, "%s: %s\n", path, mpg123_strerror(mh));
    mpg123_delete(mh);
    return NULL;
  }
  return mh;
}

static void closed(mpg123_handle *mh) {
  mpg123_close(mh);
  mpg123_delete(mh);
}

/* The length libmpg123 states of `path` once opened and its format
 * known, and after a scan, as `length` above. */
static int lengths(const char *path) {
  mpg123_handle *mh = opened(path);
  if (!mh)
    return 0;
  long rate;
  int channels, encoding;
  mpg123_getformat(mh, &rate, &channels, &encoding);
  printf("%lld,", (long long)mpg123_length64(mh));
  closed(mh);
  if (!(mh = opened(path)))
    return 0;
  if (mpg123_scan(mh) == MPG123_OK)
    printf("%lld,", (long long)mpg123_length64(mh));
  else
    printf("null,");
  closed(mh);
  return 1;
}

/* 64-bit FNV-1a of `n` bytes from `p`, on from `hash`. */
static uint64_t fnv(uint64_t hash, const unsigned char *p, size_t n) {
  for (size_t i = 0; i < n; ++i)
    hash = (hash ^ p[i]) * 0x100000001b3u;
  return hash;
}

/* The frames libmpg123 decodes of `path`, as `frames` above. */
static int frames(const char *path) {
  int err;
  mpg123_handle *mh = mpg123_new(NULL, &err);
  if (!mh)
    return 0;
  mpg123_param(mh, MPG123_ADD_FLAGS, MPG123_QUIET, 0);
  mpg123_param(mh, MPG123_REMOVE_FLAGS, MPG123_GAPLESS, 0);
  if (mpg123_open(mh, path) != MPG123_OK) {
    fprintf(stderr, "%s: %s\n", path, mpg123_strerror(mh));
    mpg123_delete(mh);
    return 0;
  }
  printf("\"frames\":[");
  int64_t num;
  unsigned char *audio;
  size_t done;
  int end, first = 1;
  do {
    end = mpg123_decode_frame64(mh, &num, &audio, &done);
    if (end == MPG123_OK) {
      long fresh = 0;
      struct mpg123_frameinfo2 info;
      mpg123_getstate(mh, MPG123_FRESH_DECODER, &fresh, NULL);
      if (mpg123_info2(mh, &info) != MPG123_OK)
        info.framesize = -1;
      printf(first ? "[%lld,%d,%d,%zu,%llu]" : ",[%lld,%d,%d,%zu,%llu]",
             (long long)mpg123_framepos64(mh), fresh != 0, info.framesize, done,
             (unsigned long long)fnv(0xcbf29ce484222325u, audio, done));
      first = 0;
    }
  } while (end == MPG123_OK || end == MPG123_NEW_FORMAT);
  putchar(']');
  mpg123_close(mh);
  mpg123_delete(mh);
  return 1;
}

/* `path` read as `how` says — "path" or "feed" — as `--stream` above. */
static void streamed(const char *path, const char *how) {
  int err, opened;
  mpg123_handle *mh = mpg123_new(NULL, &err);
  if (!mh) {
    printf("\"%s\":null", how);
    return;
  }
  mpg123_param(mh, MPG123_REMOVE_FLAGS, MPG123_GAPLESS, 0);
  FILE *fed = NULL;
  if (!strcmp(how, "path"))
    opened = mpg123_open(mh, path);
  else {
    fed = fopen(path, "rb");
    opened = fed ? mpg123_open_feed(mh) : MPG123_ERR;
  }
  printf("\"%s\":{\"open\":%d,\"frames\":[", how, opened);
  int64_t num;
  unsigned char *audio;
  size_t done, pcm = 0;
  int end = opened, first = 1;
  long long known = -1;
  int format = 0;
  while (opened == MPG123_OK) {
    end = mpg123_decode_frame64(mh, &num, &audio, &done);
    if (end == MPG123_NEW_FORMAT) {
      if (!format)
        known = (long long)mpg123_length64(mh);
      format = 1;
      continue;
    }
    if (end == MPG123_OK) {
      long fresh = 0;
      struct mpg123_frameinfo2 info;
      mpg123_getstate(mh, MPG123_FRESH_DECODER, &fresh, NULL);
      if (mpg123_info2(mh, &info) != MPG123_OK)
        info.framesize = -1;
      printf(first ? "[%lld,%d,%d,%zu,%llu]" : ",[%lld,%d,%d,%zu,%llu]",
             (long long)mpg123_framepos64(mh), fresh != 0, info.framesize, done,
             (unsigned long long)fnv(0xcbf29ce484222325u, audio, done));
      first = 0;
      pcm += done;
      continue;
    }
    if (end == MPG123_NEED_MORE && fed) {
      unsigned char in[4096];
      size_t n = fread(in, 1, sizeof in, fed);
      if (n > 0 && mpg123_feed(mh, in, n) == MPG123_OK)
        continue;
    }
    break;
  }
  struct mpg123_frameinfo2 state;
  int known_kind = opened == MPG123_OK && mpg123_info2(mh, &state) == MPG123_OK;
  printf("],\"end\":%d,\"pcm\":%zu,\"length\":[%lld,%lld],\"vbr\":%d,\"abr\":%d}", end, pcm,
         known, (long long)(opened == MPG123_OK ? mpg123_length64(mh) : MPG123_ERR),
         known_kind ? (int)state.vbr : -1, known_kind ? state.abr_rate : 0);
  mpg123_close(mh);
  mpg123_delete(mh);
  if (fed)
    fclose(fed);
}

/* `path` played as `--open` above. */
static int played(const char *path) {
  char name[4096];
  if (snprintf(name, sizeof name, "%s.mpg123", path) >= (int)sizeof name)
    return 0;
  FILE *out = fopen(name, "wb");
  int err;
  mpg123_handle *mh = mpg123_new(NULL, &err);
  if (!out || !mh)
    return 0;
  mpg123_param(mh, MPG123_ADD_FLAGS, MPG123_QUIET, 0);
  int open = mpg123_open(mh, path), channels = 0, encoding, vbr = -1, abr = 0, end = open;
  long rate;
  long long length = -1;
  size_t pcm = 0;
  /* Of a stream it finds no frame of, the format is never known. */
  if (open == MPG123_OK && (end = mpg123_getformat(mh, &rate, &channels, &encoding)) == MPG123_OK) {
    struct mpg123_frameinfo2 info;
    length = (long long)mpg123_length64(mh);
    if (mpg123_info2(mh, &info) == MPG123_OK) {
      vbr = (int)info.vbr;
      abr = info.abr_rate;
    }
    unsigned char buf[16384];
    size_t done;
    do {
      end = mpg123_read(mh, buf, sizeof buf, &done);
      pcm += fwrite(buf, 1, done, out);
    } while (end == MPG123_OK || end == MPG123_NEW_FORMAT);
  }
  printf("{\"open\":%d,\"length\":%lld,\"vbr\":%d,\"abr\":%d,\"end\":%d,\"channels\":%d,"
         "\"pcm\":%zu}\n",
         open, length, vbr, abr, end, channels, pcm);
  mpg123_close(mh);
  mpg123_delete(mh);
  return fclose(out) == 0;
}

int main(int argc, char **argv) {
  if (mpg123_init() != MPG123_OK)
    return 1;
  if (argc > 1 && !strcmp(argv[1], "--open")) {
    int wrote = 1;
    for (int a = 2; a < argc && wrote; ++a)
      wrote = played(argv[a]);
    mpg123_exit();
    return !wrote;
  }
  if (argc > 1 && !strcmp(argv[1], "--stream")) {
    for (int a = 2; a < argc; ++a) {
      putchar('{');
      streamed(argv[a], "path");
      putchar(',');
      streamed(argv[a], "feed");
      printf("}\n");
    }
    mpg123_exit();
    return 0;
  }
  for (int a = 1; a < argc; ++a) {
    int err;
    mpg123_handle *mh = mpg123_new(NULL, &err);
    if (!mh)
      return 1;
    mpg123_param(mh, MPG123_ADD_FLAGS, MPG123_QUIET | MPG123_PICTURE, 0);
    if (mpg123_open(mh, argv[a]) != MPG123_OK) {
      fprintf(stderr, "%s: %s\n", argv[a], mpg123_strerror(mh));
      return 1;
    }
    unsigned char buf[16384];
    size_t done, pcm = 0;
    int end;
    do {
      end = mpg123_read(mh, buf, sizeof buf, &done);
      pcm += done;
    } while (end == MPG123_OK || end == MPG123_NEW_FORMAT);
    mpg123_id3v1 *v1;
    mpg123_id3v2 *v2;
    if (mpg123_id3(mh, &v1, &v2) != MPG123_OK) {
      fprintf(stderr, "%s: %s\n", argv[a], mpg123_strerror(mh));
      return 1;
    }
    printf("{\"end\":%d,\"pcm\":%zu,\"length\":[", end, pcm);
    if (!lengths(argv[a]))
      return 1;
    printf("%lld],", (long long)mpg123_length64(mh));
    if (!frames(argv[a]))
      return 1;
    printf(",\"v1\":");
    if (v1) {
      putchar('{');
      field("title", v1->title, sizeof v1->title, 1);
      field("artist", v1->artist, sizeof v1->artist, 0);
      field("album", v1->album, sizeof v1->album, 0);
      field("year", v1->year, sizeof v1->year, 0);
      field("comment", v1->comment, sizeof v1->comment, 0);
      printf(",\"genre\":%u}", v1->genre);
    } else
      printf("null");
    printf(",\"v2\":");
    if (v2) {
      printf("{\"version\":%u,\"title\":", v2->version);
      string(v2->title);
      printf(",\"artist\":");
      string(v2->artist);
      printf(",\"album\":");
      string(v2->album);
      printf(",\"year\":");
      string(v2->year);
      printf(",\"genre\":");
      string(v2->genre);
      printf(",\"comment\":");
      string(v2->comment);
      printf(",\"text\":[");
      for (size_t i = 0; i < v2->texts; ++i) {
        printf(i ? ",{\"id\":" : "{\"id\":");
        bytes((const unsigned char *)v2->text[i].id, sizeof v2->text[i].id);
        printf(",\"text\":");
        string(&v2->text[i].text);
        putchar('}');
      }
      printf("],\"extra\":[");
      for (size_t i = 0; i < v2->extras; ++i) {
        printf(i ? ",{\"description\":" : "{\"description\":");
        string(&v2->extra[i].description);
        printf(",\"text\":");
        string(&v2->extra[i].text);
        putchar('}');
      }
      printf("],\"picture\":[");
      for (size_t i = 0; i < v2->pictures; ++i) {
        const mpg123_picture *pic = &v2->picture[i];
        printf(i ? ",{\"type\":%u,\"description\":" : "{\"type\":%u,\"description\":",
               (unsigned)(unsigned char)pic->type);
        string(&pic->description);
        printf(",\"mime\":");
        string(&pic->mime_type);
        printf(",\"data\":");
        bytes(pic->data, pic->size);
        putchar('}');
      }
      printf("]}");
    } else
      printf("null");
    printf("}\n");
    mpg123_close(mh);
    mpg123_delete(mh);
  }
  mpg123_exit();
  return 0;
}
