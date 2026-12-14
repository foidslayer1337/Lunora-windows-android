/* Per-track streaming loudness control. Input is interleaved float, after
 * tone controls and before the user's volume. No allocation on the audio thread. */
#pragma once
#include <math.h>
#include <stddef.h>
#include <string.h>

enum { LEVEL_CHANNELS=64, LEVEL_BINS=161 };
typedef struct { double b0,b1,b2,a1,a2; } LevelFilter;
typedef struct { double p,q; } LevelMemory;
typedef struct {
    unsigned rate, channels, block;
    double attack, rise, slow, release;
    LevelFilter shelf, highpass;
    LevelMemory memory[LEVEL_CHANNELS][2];
    double energy, window[4], gain, target, limiter;
    unsigned frames, blocks, active, histogram[LEVEL_BINS];
    int enabled;
} TrackLevel;

static void level_setup(TrackLevel *s, unsigned rate, unsigned channels) {
    memset(s,0,sizeof(*s));
    s->rate=rate;
    s->channels=channels;
    s->block=rate/10;
    s->gain=s->target=s->limiter=1;
    s->attack=1-exp(-1.0/(rate*.065));
    s->rise=1-exp(-1.0/(rate*.23));
    s->slow=1-exp(-1.0/(rate*3.0));
    s->release=1-exp(-1.0/(rate*.18));
    /* K-weighting, calculated for the negotiated sample rate. */
    const double pi=3.141592653589793;
    double k=tan(pi*1681.974450955533/rate), u=k/.7071752369554196;
    double a=pow(10,3.999843853973347/20), b=pow(a,.4996667741545416);
    double den=1+u+k*k;
    s->shelf=(LevelFilter){(a+b*u+k*k)/den,2*(k*k-a)/den,(a-b*u+k*k)/den,
                           2*(k*k-1)/den,(1-u+k*k)/den};
    k=tan(pi*38.13547087602444/rate);
    u=k/.5003270373238773;
    den=1+u+k*k;
    s->highpass=(LevelFilter){1,-2,1,2*(k*k-1)/den,(1-u+k*k)/den};
}

static inline double weighted(LevelFilter f, LevelMemory *m, double x) {
    double y=f.b0*x+m->p;
    m->p=f.b1*x-f.a1*y+m->q;
    m->q=f.b2*x-f.a2*y;
    return y;
}

static void level_measure(TrackLevel *s) {
    s->window[s->blocks++%4]=s->energy/s->frames;
    s->energy=0;
    s->frames=0;
    double sum=0;
    for (int i=0;i<4;i++) sum+=s->window[i];
    double power=sum/(s->blocks<4?s->blocks:4);
    if (power<.00004) return; /* silence and very quiet tails cannot raise gain */
    double loud=-.691+10*log10(power);
    if (s->blocks<4) {
        /* Attenuate a loud opening early. Don't amplify the first transient. */
        s->target=fmin(1,pow(10,fmax(-18,-18-loud)/20));
        return;
    }
    int bin=(int)fmin(LEVEL_BINS-1,fmax(0,round((loud+60)*2)));
    ++s->histogram[bin];
    ++s->active;
    /* Use the louder fifth of active 400 ms windows as a stable track
     * reference. A quiet verse or single drum hit shouldn't move the knob. */
    unsigned rank=s->active/5;
    int i=LEVEL_BINS-1;
    for (;i>0 && rank>=s->histogram[i];--i) rank-=s->histogram[i];
    double db=fmax(-18,fmin(9,-18-(i*.5-60)));
    /* A long, quiet opening must not keep the full boost when the chorus
     * arrives. Allow 4 dB of movement above the track target. */
    db=fmin(db,fmax(-18,-14-loud));
    s->target=pow(10,db/20);
}

static void level_process(TrackLevel *s, float *pcm, size_t frames, int enabled) {
    if (!enabled) {
        if (s->enabled) level_setup(s,s->rate,s->channels);
        return;
    }
    if (s->rate<8000 || s->channels==0 || s->channels>LEVEL_CHANNELS) return;
    s->enabled=1;
    for (size_t t=0;t<frames;++t,pcm+=s->channels) {
        double peak=0;
        for (unsigned ch=0;ch<s->channels;++ch) {
            double x=pcm[ch];
            peak=fmax(peak,fabs(x));
            double y=weighted(s->shelf,&s->memory[ch][0],x);
            y=weighted(s->highpass,&s->memory[ch][1],y);
            s->energy+=y*y;
        }
        if (++s->frames==s->block) level_measure(s);
        double speed=s->target<s->gain?s->attack:(s->active<25?s->rise:s->slow);
        s->gain+=(s->target-s->gain)*speed;
        /* Linked sample-peak guard preserves the left/right balance. */
        s->limiter+=(1-s->limiter)*s->release;
        if (peak*s->gain*s->limiter>.97) s->limiter=.97/(peak*s->gain);
        for (unsigned ch=0;ch<s->channels;++ch) pcm[ch]*=(float)(s->gain*s->limiter);
    }
}
