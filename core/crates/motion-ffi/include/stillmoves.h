/* Still Moves: C interface. Paths and texts are UTF-8. Every function is safe to call from any thread.
 *
 * Functions return 0 or an error number; the numbers never change:
 *  1 truncated            2 damaged              3 unknown_format      4 not_motion_photo
 *  5 video_missing        6 already_motion_photo 7 pair_mismatch       8 pair_id_missing
 *  9 invalid_content_id  10 unsupported         11 too_large          12 output_exists
 * 13 io                  14 self_check         100 bad_argument      101 internal
 *
 * If `json` is not NULL it receives a text: the result, or {"code":...,"message":...} on failure.
 * Release it with sm_free_text. Existing output files are never replaced.
 */
#ifndef STILLMOVES_H
#define STILLMOVES_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

/* {"kind":"samsung_heic|samsung_jpeg|android_heic|android_jpeg|iphone_still|ordinary|damaged",
 *  "container":"heic|jpeg|movie|other","make":text|null,"model":text|null,
 *  "video":{"offset":n,"length":n}|null,"still_time_us":n|null,"content_id":text|null,
 *  "issue":{"code":...,"message":...}|null}
 * A damaged photo is a result (0), not a failure. */
int32_t sm_inspect_file(const char *path, char **json);
int32_t sm_inspect(const uint8_t *data, size_t len, char **json);

/* First guess from both ends of a file (128 KiB and 64 KiB are plenty) of `total` bytes.
 * {"kind":text|null,"video":...|null}; kind null means: use sm_inspect_file. */
int32_t sm_inspect_quick(const uint8_t *head, size_t head_len, const uint8_t *tail, size_t tail_len,
                         uint64_t total, char **json);

/* {"duration_us":n,"still_time_us":n|null,"content_id":text|null} */
int32_t sm_inspect_video_file(const char *path, char **json);

/* Conversions. On success the text is
 * {"result":"written|resumed|already_done","content_id":text|null,"still_time_us":n|null,
 *  "keep_original":bool,"dropped":[{"code":text,"detail":text,"important":bool}...],"hints":[same]}
 *
 * READ "dropped" BEFORE OFFERING TO DELETE AN ORIGINAL. It lists what the result does not contain;
 * "keep_original" is true if an important entry is among them. Codes:
 *   samsung_sound, samsung_depth, samsung_other  extra data of Samsung's camera (important)
 *   samsung_edit     edit record, and fingerprint of the original's path (important unless the record clearly
 *                    says that the photo was never edited, and nothing else)
 *   samsung_note     time stamp, colour, watermark text, camera mode (not important; the time stamp is if it
 *                    was the only one and could not be used)
 *   maker_note       the camera's private EXIF block; iPhone pairing needs its place (important unless Samsung)
 *   movie_location, movie_time, movie_device     (important if the photo does not say it either)
 *   movie_lens, movie_layout                     lens details, display size (not important)
 *   movie_tag, movie_track                       (important unless known to be technical; so are all texts)
 * Not listed because replaced on purpose: motion photo markers and an earlier pairing identifier.
 *   hdr_index        a wrong size in the HDR index, corrected (important)
 * Hints: no_capture_time, time_from_samsung_data, hdr_index_corrected, android_mark_unusual.
 *
 * A file with its real name is always complete: it is written under a temporary name (.stillmoves-*.part),
 * flushed, read back, compared with the original and only then renamed. Of an iPhone pair the movie is
 * named first, so IF THE PHOTO EXISTS THE PAIR IS COMPLETE. After an interruption call again with the same
 * arguments: "resumed" means the missing photo was added, "already_done" that both files were there and
 * correct. Error 12 (output_exists) means that a different file has the name.
 *
 * Refused with error 10: photos with two clips, image sequences, fragmented clips, over 20000 items, broken
 * EXIF (to iPhone), a wrong HDR picture index, more than 64 KB of EXIF or XMP in a JPEG; video other than
 * H.264 and HEVC (to iPhone: hvc1 only); sound other than AAC and 16-bit PCM (to iPhone also Apple Lossless;
 * to Samsung only up to 65 kHz). */

/* content_id: NULL to derive one from the photo. still_time_us: negative to use the recorded moment. */
int32_t sm_to_iphone_file(const char *photo, const char *still_out, const char *video_out,
                          const char *content_id, int64_t still_time_us, char **json);

/* allow_mismatch: combine files whose identifiers differ or are missing. */
int32_t sm_to_samsung_file(const char *still, const char *video, const char *out, bool allow_mismatch,
                           int64_t still_time_us, char **json);

/* Delete temporary files of interrupted conversions. {"deleted":n}
 * Files of a conversion that is still running look the same: pass an age no conversion reaches, such as 3600.
 * With 0 a running conversion would lose its files. */
int32_t sm_remove_leftovers(const char *folder, uint64_t older_than_seconds, char **json);

void sm_free_text(char *text);

#ifdef __cplusplus
}
#endif
#endif
