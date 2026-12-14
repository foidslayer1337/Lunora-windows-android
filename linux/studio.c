/* In-place stereo/multichannel filter for Lunora's private GStreamer bin. */
#include <gst/audio/gstaudiofilter.h>
#include "studio.h"
#include "../audio/level.h"

typedef struct {
    GstAudioFilter parent;
    Studio dsp;
    Mix target;
    TrackLevel level;
    gboolean normalize;
} LunoraStudio;

typedef GstAudioFilterClass LunoraStudioClass;
G_DEFINE_TYPE(LunoraStudio, lunora_studio, GST_TYPE_AUDIO_FILTER)

enum { PROP_GAINS=1, PROP_NORMALIZE };

static void set_gains(GObject *object, guint prop, const GValue *value, GParamSpec *spec) {
    LunoraStudio *self=(LunoraStudio *)object;
    if (prop==PROP_NORMALIZE) {
        GST_OBJECT_LOCK(self);
        self->normalize=g_value_get_boolean(value);
        GST_OBJECT_UNLOCK(self);
        return;
    }
    if (prop!=PROP_GAINS) {
        G_OBJECT_WARN_INVALID_PROPERTY_ID(object,prop,spec);
        return;
    }
    const char *p=g_value_get_string(value);
    if (!p) return;
    double db[BANDS];
    for (int i=0; i<BANDS; ++i) {
        char *end;
        db[i]=g_ascii_strtod(p,&end);
        if (p==end || !isfinite(db[i]) || *end!=(i==BANDS-1 ? '\0' : ',')) return;
        db[i]=CLAMP(db[i],-20,20);
        if (i<BANDS-1) p=end+1;
    }
    Mix next=studio_mix(db);
    GST_OBJECT_LOCK(self);
    self->target=next;
    GST_OBJECT_UNLOCK(self);
}

static gboolean setup(GstAudioFilter *filter, const GstAudioInfo *info) {
    int channels=GST_AUDIO_INFO_CHANNELS(info);
    if (channels<1 || channels>CHANNELS || GST_AUDIO_INFO_RATE(info)<44100) return FALSE;
    LunoraStudio *self=(LunoraStudio *)filter;
    studio_setup(&self->dsp,GST_AUDIO_INFO_RATE(info),channels);
    level_setup(&self->level,GST_AUDIO_INFO_RATE(info),channels);
    return TRUE;
}

static GstFlowReturn process(GstBaseTransform *base, GstBuffer *buffer) {
    LunoraStudio *self=(LunoraStudio *)base;
    if (GST_BUFFER_FLAG_IS_SET(buffer,GST_BUFFER_FLAG_DISCONT)) studio_reset(&self->dsp);
    GST_OBJECT_LOCK(self);
    Mix goal=self->target;
    gboolean normalize=self->normalize;
    GST_OBJECT_UNLOCK(self);
    GstMapInfo map;
    if (!gst_buffer_map(buffer,&map,GST_MAP_READWRITE)) return GST_FLOW_ERROR;
    size_t frames=map.size/(sizeof(float)*self->dsp.channels);
    studio_process(&self->dsp,goal,(float *)map.data,frames);
    level_process(&self->level,(float *)map.data,frames,normalize);
    gst_buffer_unmap(buffer,&map);
    return GST_FLOW_OK;
}

static void lunora_studio_class_init(LunoraStudioClass *klass) {
    GObjectClass *object=G_OBJECT_CLASS(klass);
    object->set_property=set_gains;
    g_object_class_install_property(object,PROP_NORMALIZE,
        g_param_spec_boolean("normalize","Volume leveling","Balance successive tracks",FALSE,
                             G_PARAM_WRITABLE|G_PARAM_STATIC_STRINGS));
    g_object_class_install_property(object,PROP_GAINS,
        g_param_spec_string("gains","Gains","Ten ISO gains in dB, comma separated",
                            NULL,G_PARAM_WRITABLE|G_PARAM_STATIC_STRINGS));
    gst_element_class_set_static_metadata(GST_ELEMENT_CLASS(klass),
        "Studio C","Filter/Effect/Audio","Lunora ten-band equalizer","Lunora");
    GstCaps *caps=gst_caps_from_string(
        "audio/x-raw,format=F32LE,layout=interleaved,rate=(int)[44100,2147483647],channels=(int)[1,64]");
    gst_audio_filter_class_add_pad_templates(klass,caps);
    gst_caps_unref(caps);
    klass->setup=setup;
    GST_BASE_TRANSFORM_CLASS(klass)->transform_ip=process;
}

static void lunora_studio_init(LunoraStudio *self) {
    self->target.dry=1;
    gst_base_transform_set_in_place(GST_BASE_TRANSFORM(self),TRUE);
}

static gboolean register_filter(GstPlugin *plugin) {
    return gst_element_register(plugin,"lunorastudio",GST_RANK_NONE,lunora_studio_get_type());
}

#define PACKAGE "lunora"
GST_PLUGIN_DEFINE(GST_VERSION_MAJOR,GST_VERSION_MINOR,lunorastudio,"Studio C",
                  register_filter,"2.4.1","Proprietary","Lunora",
                  "https://github.com/foidslayer1337/Lunora-windows-android")
