/* SPDX-License-Identifier: MIT */
#ifndef CHILPA_PIPEWIRE_DSD_H
#define CHILPA_PIPEWIRE_DSD_H

#include <pipewire/pipewire.h>
#include <spa/param/audio/dsd-utils.h>
#include <spa/param/buffers.h>
#include <spa/utils/result.h>
#include <stdbool.h>
#include <stdint.h>
#include <stddef.h>

#define DSD_FRAME_BYTES 8u
#define DSD_MAX_BUFFERS 8u
#define DSD_MAX_BUFFER_BYTES 65536u
#define DSD_MAX_LINKS 8u
#define DSD_ERROR_BYTES 256u
#define DSD_OPEN_NS 800000000ll
/* After a drain, what the device still has to play: its delay and the last
 * chunk, a little margin, and never more than this. */
#define DSD_SETTLE_MARGIN_NS 2000000ull
#define DSD_SETTLE_MAX_NS 1000000000ull
/* The cycles a pause waits for the sink to read the last chunk. It is handed
 * over and read within the first one counted, the second shows the read is
 * over, and the third is margin. The bound covers three cycles of the largest
 * quantum, 8192, when the graph runs at the DSD's own rate (279 ms at DSD64).
 * In a slower graph the pause may end at the bound, with the chunk read. */
#define DSD_HANDOFF_CYCLES 3u
#define DSD_HANDOFF_NS 400000000ll

struct dsd_caps {
    uint64_t serial;
    uint32_t be_rates;
    uint32_t le_rates;
};

struct dsd_session;
struct dsd_link {
    struct dsd_session *session;
    struct pw_link *proxy;
    struct spa_hook listener;
    uint32_t id;
    bool valid;
    bool format_valid;
};

/* All callbacks run on the owned thread loop, including process (no RT_PROCESS).
 * Calls from the producer hold that same lock. No callback waits, allocates a
 * payload buffer, logs, or touches the filesystem. Each live sink owns at most
 * a half-second ring, eight 64 KiB mapped buffers, eight links and one loop.
 * Query sessions have no stream/ring and are destroyed after the roundtrip. */
struct dsd_session {
    struct pw_thread_loop *loop;
    struct pw_context *context;
    struct pw_core *core;
    struct pw_registry *registry;
    struct pw_node *target;
    struct pw_stream *stream;
    struct spa_hook core_listener, registry_listener, node_listener, stream_listener;
    struct dsd_link links[DSD_MAX_LINKS];
    const char *name;
    struct dsd_caps caps;
    uint64_t expected_serial;
    uint32_t core_cookie, expected_cookie;
    uint32_t target_id;
    uint32_t rate;
    int32_t interleave;
    int sync_seq, done_seq, error;
    /* The code of the first error the server sent. A refusal reaches the
     * stream first, which reports it as -EIO; the server's own code comes
     * with the core's error event, in the same dispatch. */
    int server_error;
    char message[DSD_ERROR_BYTES];
    enum pw_stream_state state;
    bool started_loop, physical, closing, opened, format_valid;
    /* The server honors reliable transport (PipeWire 1.6 and later). Without
     * it a queued chunk can replace one the sink has not read. */
    bool reliable;
    bool active, paused, draining, drain_requested, drained;
    /* Playing, with its route confirmed since it last became active. PipeWire
     * suspends a stream that is not playing and clears its format; only a
     * live stream treats that as a failure. */
    bool live;
    bool xrun;
    /* A pause is waiting for the sink to read what it was handed: nothing is
     * queued, and the cycles that pass are counted by their tick. */
    bool settling;
    uint32_t idle_cycles;
    uint64_t idle_tick;
    uint32_t buffer_count, param_count;
    /* Frames in the last chunk queued, and when a drained stream's last
     * payload has reached the device (monotonic nanoseconds). */
    uint32_t last_chunk;
    uint64_t settle_until;
    /* The device delay read when the drain was asked for, while the stream
     * still streamed, in ticks of num/denom seconds. */
    int64_t drain_delay;
    uint32_t drain_num, drain_denom;
    uint8_t *ring;
    size_t capacity;
    uint64_t read_at, write_at;
    uint64_t submitted;
    uint64_t last_delay;
};

bool dsd_choice_contains(uint32_t type, const int32_t *values, uint32_t count, int32_t wanted);
bool dsd_format_matches(const struct spa_pod *pod, uint32_t rate, int32_t interleave);
bool dsd_reliable_server(const char *version);
uint64_t dsd_settle_ns(uint32_t rate, int64_t delay, uint32_t num, uint32_t denom, uint32_t chunk);
void dsd_collect_format(const struct spa_pod *pod, struct dsd_caps *caps);
size_t dsd_ring_write(struct dsd_session *s, const uint8_t *bytes, size_t frames);
size_t dsd_ring_read(struct dsd_session *s, uint8_t *bytes, size_t frames);
void dsd_fail(struct dsd_session *s, int error, const char *message);
bool dsd_route_ready(struct dsd_session *s);
int dsd_roundtrip(struct dsd_session *s, const struct timespec *deadline);
struct dsd_session *dsd_session_new(const char *name, uint64_t serial, uint32_t cookie, struct timespec *deadline);
int dsd_session_start_stream(struct dsd_session *s, const struct timespec *deadline);
void dsd_stream_format(void *data, uint32_t id, const struct spa_pod *param);

int chilpa_pw_dsd_query(const char *name, struct dsd_caps *caps, char *error, size_t size);
/* On failure `code` receives the negative errno the server sent, or else the
 * one the session failed with: -ENOENT is the server refusing to link the
 * stream. */
struct dsd_session *chilpa_pw_dsd_open(const char *name, uint64_t serial,
        uint32_t cookie, uint32_t rate, int32_t interleave, char *error, size_t size,
        int *code);
int64_t chilpa_pw_dsd_write(struct dsd_session *s, const uint8_t *bytes, size_t size);
int chilpa_pw_dsd_pause(struct dsd_session *s, bool paused);
int chilpa_pw_dsd_flush(struct dsd_session *s);
int chilpa_pw_dsd_drain(struct dsd_session *s);
uint64_t chilpa_pw_dsd_held(struct dsd_session *s);
void chilpa_pw_dsd_error(struct dsd_session *s, char *error, size_t size);
uint64_t chilpa_pw_dsd_serial(struct dsd_session *s);
uint32_t chilpa_pw_dsd_cookie(struct dsd_session *s);
void chilpa_pw_dsd_close(struct dsd_session *s);

#endif
