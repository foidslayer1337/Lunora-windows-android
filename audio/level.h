/* Per-track streaming loudness control. Input is interleaved float, after
 * tone controls and before the user's volume. No allocation on the audio thread. */
#pragma once
#include <math.h>
#include <stddef.h>
#include <string.h>

enum { LEVEL_CHANNELS=64, LEVEL_BINS=161, LEVEL_HISTORY=80 };
typedef struct { double b0,b1,b2,a1,a2; } LevelFilter;
typedef struct { double p,q; } LevelMemory;
typedef struct {
    unsigned rate, channels, block;
    double attack, rise, recovery, release;
    double short_decay, fast_decay, short_power, fast_power, ceiling;
    double guard, guard_release;
    LevelFilter shelf, highpass;
    LevelMemory memory[LEVEL_CHANNELS][2];
    double energy, gain, target, limiter;
    unsigned history[LEVEL_HISTORY], cursor;
    unsigned frames, active, histogram[LEVEL_BINS];
    int enabled;
} TrackLevel;

static void level_setup(TrackLevel *s, unsigned rate, unsigned channels) {
    memset(s,0,sizeof(*s));
    s->rate=rate;
    s->channels=channels;
    s->block=rate/5;
    s->gain=s->target=s->limiter=s->guard=1;
    s->attack=1-exp(-1.0/(rate*.090));
    s->rise=1-exp(-1.0/(rate*.17));
    s->recovery=exp(log(10)*.65/(20*rate)); /* 0.65 dB/s */
    s->short_decay=1-exp(-1.0/(rate*.018));
    s->fast_decay=1-exp(-1.0/(rate*.003));
    s->guard_release=1-exp(-1.0/(rate*.080));
    s->ceiling=pow(10,(-18+.691)/10);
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
    double power=s->energy/s->frames;
    s->energy=0;
    s->frames=0;
    if (power<.00004) {
        /* Never wind up gain in a gap or fade. */
        s->target=fmin(s->gain,s->target);
        return;
    }
    double loud=-.691+10*log10(power);
    unsigned bin=(unsigned)fmin(LEVEL_BINS-1,fmax(0,round((loud+60)*2)));
    /* Recent active audio, excluding the loudest third. One isolated
     * drum hit must not turn down the rest of the track. */
    if (s->active==LEVEL_HISTORY) --s->histogram[s->history[s->cursor]];
    else ++s->active;
    s->history[s->cursor]=bin;
    s->cursor=(s->cursor+1)%LEVEL_HISTORY;
    ++s->histogram[bin];
    unsigned rank=s->active/3;
    int i=LEVEL_BINS-1;
    for (;i>0 && rank>=s->histogram[i];--i) rank-=s->histogram[i];
    /* A long intro must not dominate a new, sustained louder part.
     * Require three of the last five blocks, so a single beat spanning
     * a block boundary cannot reset the reference. */
    if (s->active>=5) {
        unsigned first=0,second=0,third=0;
        for (unsigned j=1;j<=5;++j) {
            unsigned v=s->history[(s->cursor+LEVEL_HISTORY-j)%LEVEL_HISTORY];
            if (v>=first) { third=second; second=first; first=v; }
            else if (v>=second) { third=second; second=v; }
            else if (v>third) third=v;
        }
        if (third>(unsigned)i) i=(int)third;
    }
    double db=fmax(-24,fmin(6,-18-(i*.5-60)));
    if (s->active<2) db=fmin(0,db);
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
        double peak=0, energy=0;
        for (unsigned ch=0;ch<s->channels;++ch) {
            double x=pcm[ch];
            peak=fmax(peak,fabs(x));
            double y=weighted(s->shelf,&s->memory[ch][0],x);
            y=weighted(s->highpass,&s->memory[ch][1],y);
            energy+=y*y;
        }
        s->energy+=energy;
        if (++s->frames==s->block) level_measure(s);
        if (s->target<s->gain) s->gain+=(s->target-s->gain)*s->attack;
        else if (s->active<=6) s->gain+=(s->target-s->gain)*s->rise;
        else s->gain=fmin(s->target,s->gain*s->recovery);

        /* The track estimate cannot anticipate a drop. Guard the output
         * from the first samples, independently of decoder packet size.
         * Leave 4.5 dB for attacks and 1.5 dB for sustained changes. */
        s->fast_power+=(energy-s->fast_power)*s->fast_decay;
        s->short_power+=(energy-s->short_power)*s->short_decay;
        double pressure=fmax(s->fast_power*.35481339,s->short_power*.70794578);
        s->guard=fmin(s->gain,s->guard+(s->gain-s->guard)*s->guard_release);
        if (pressure*s->guard*s->guard>s->ceiling)
            s->guard=sqrt(s->ceiling/pressure);
        double gain=s->guard;
        /* Linked sample-peak guard preserves the left/right balance. */
        s->limiter+=(1-s->limiter)*s->release;
        if (peak*gain*s->limiter>.97) s->limiter=.97/(peak*gain);
        for (unsigned ch=0;ch<s->channels;++ch) pcm[ch]*=(float)(gain*s->limiter);
    }
}

