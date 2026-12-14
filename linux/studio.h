/* Studio C: parallel octave filters, one history per channel.
 * The app control thread calculates the mix. Streaming only reads a snapshot. */
#pragma once
#include <complex.h>
#include <math.h>
#include <stddef.h>
#include <string.h>

enum { BANDS = 10, CHANNELS = 64 };
typedef struct { double a, feedback, decay; } Resonator;
typedef struct { double dry, wet[BANDS]; } Mix;
typedef struct { double x1, x2, y1[BANDS], y2[BANDS]; } Channel;
typedef struct {
    Resonator filters[BANDS];
    Channel history[CHANNELS];
    Mix current, goal;
    unsigned fade, remaining, channels;
    int fresh;
} Studio;

static Resonator resonator(int band, int rate) {
    double angle = 6.283185307179586 * (31.25 * (1 << band)) / rate;
    double edge = angle / sqrt(2.0);
    double width = (cos(edge) - cos(angle)) / sin(edge);
    return (Resonator){width/(1+width), 2*cos(angle)/(1+width), (1-width)/(1+width)};
}

static Mix studio_mix(const double db[BANDS]) {
    Mix mix = {.dry=1};
    double peak = 1;
    for (int i=0; i<BANDS; ++i) {
        double g = pow(10, db[i]/20);
        mix.wet[i] = g - 1;
        peak = fmax(peak, g*g);
    }
    /* Use the same frequency grid as desktop/AudioProfile.cs so gain does
     * not jump when a playlist switches between sample rates. */
    const int rates[] = {32000,44100,48000,96000};
    for (int j=0; j<4; ++j) {
        int rate = rates[j];
        Resonator r[BANDS];
        for (int i=0; i<BANDS; ++i) r[i] = resonator(i,rate);
        for (double hz=16; hz<rate*.499; hz*=exp2(1.0/32)) {
            double complex z = cexp(-I * 6.283185307179586 * hz/rate), h = 1;
            for (int i=0; i<BANDS && 31.25*(1<<i)<rate*.5; ++i) {
                h += mix.wet[i]*r[i].a*(1-z*z)/(1-r[i].feedback*z+r[i].decay*z*z);
            }
            peak = fmax(peak,creal(h)*creal(h)+cimag(h)*cimag(h));
        }
    }
    mix.dry = 1/sqrt(peak);
    for (int i=0; i<BANDS; ++i) mix.wet[i] *= mix.dry;
    return mix;
}

static void studio_reset(Studio *s) {
    memset(s->history,0,sizeof(s->history));
    s->fresh=1;
    s->remaining=0;
}

static void studio_setup(Studio *s, unsigned rate, unsigned channels) {
    s->channels=channels;
    s->fade=rate/100;
    for (int i=0; i<BANDS; ++i) s->filters[i]=resonator(i,rate);
    studio_reset(s);
}

static int studio_flat(Mix mix) {
    for (int i=0; i<BANDS; ++i) if (mix.wet[i]!=0) return 0;
    return mix.dry==1;
}

static void studio_process(Studio *s, Mix goal, float *pcm, size_t frames) {
    if (s->fresh) {
        s->current=s->goal=goal;
        s->fresh=0;
    } else if (memcmp(&goal,&s->goal,sizeof(Mix))) {
        if (!s->remaining && studio_flat(s->goal)) memset(s->history,0,sizeof(s->history));
        s->goal=goal;
        s->remaining=s->fade;
    }
    if (!s->remaining && studio_flat(goal)) return;
    for (size_t t=0; t<frames; ++t) {
        if (s->remaining) {
            double step=1.0/s->remaining;
            s->current.dry += (goal.dry-s->current.dry)*step;
            for (int i=0; i<BANDS; ++i)
                s->current.wet[i] += (goal.wet[i]-s->current.wet[i])*step;
            if (--s->remaining==0) s->current=goal;
        }
        for (unsigned ch=0; ch<s->channels; ++ch) {
            Channel *h=&s->history[ch];
            double x=*pcm, out=s->current.dry*x;
            for (int i=0; i<BANDS; ++i) {
                Resonator r=s->filters[i];
                double y=r.a*(x-h->x2)+r.feedback*h->y1[i]-r.decay*h->y2[i];
                h->y2[i]=h->y1[i];
                h->y1[i]=fabs(y)<1e-25 ? 0 : y;
                out+=s->current.wet[i]*y;
            }
            h->x2=h->x1;
            h->x1=x;
            *pcm++=(float)out;
        }
    }
}
