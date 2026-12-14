/* VLC 3 clears its audio-filter list on every SetEqualizer call. Use its
 * dedicated post-EQ visualization hook, which receives the PCM before volume.
 * This module only processes audio and never requests a video output. */
#define MODULE_STRING "lunoralevel"
#define MODULE_NAME lunoralevel
#define __PLUGIN__ 1
#include <winsock2.h>
/* VLC's Windows headers wrap POSIX poll before declaring vlc_poll. */
static inline int poll(struct pollfd *fds, unsigned n, int timeout) {
    return WSAPoll(fds,n,timeout);
}
#include <vlc_common.h>
#include <vlc_plugin.h>
#include <vlc_aout.h>
#include <vlc_filter.h>
#include <vlc_block.h>
#include "../../audio/level.h"

static volatile LONG enabled=0;
__declspec(dllexport) void lunora_normalize(int value) {
    InterlockedExchange(&enabled,value!=0);
}

struct filter_sys_t { TrackLevel level; };

static block_t *process(filter_t *filter, block_t *block) {
    TrackLevel *s=&filter->p_sys->level;
    level_process(s,(float *)block->p_buffer,block->i_buffer/(sizeof(float)*s->channels),
                  InterlockedCompareExchange(&enabled,0,0));
    return block;
}

static int activate(vlc_object_t *object) {
    filter_t *filter=(filter_t *)object;
    audio_sample_format_t *fmt=&filter->fmt_in.audio;
    if (!fmt->i_channels || fmt->i_channels>LEVEL_CHANNELS || fmt->i_rate<8000)
        return VLC_EGENERIC;
    filter->p_sys=calloc(1,sizeof(*filter->p_sys));
    if (!filter->p_sys) return VLC_ENOMEM;
    fmt->i_format=VLC_CODEC_FL32;
    fmt->i_bitspersample=32;
    fmt->i_bytes_per_frame=sizeof(float)*fmt->i_channels;
    fmt->i_frame_length=1;
    filter->fmt_out.audio=*fmt;
    filter->pf_audio_filter=process;
    level_setup(&filter->p_sys->level,fmt->i_rate,fmt->i_channels);
    return VLC_SUCCESS;
}

static void deactivate(vlc_object_t *object) {
    free(((filter_t *)object)->p_sys);
}

vlc_module_begin()
    set_description("Lunora track loudness")
    set_capability("visualization", 0)
    add_shortcut("lunoralevel")
    set_callbacks(activate,deactivate)
vlc_module_end()
