/* Exercise the first 100 ms of loud passages as well as settled playback. */
#include "level.h"
#include <assert.h>
#include <stdio.h>

static double tone(TrackLevel *s, double amplitude, unsigned ms) {
    unsigned frames=s->rate*ms/1000;
    double sum=0;
    for (unsigned i=0;i<frames;++i) {
        float x=(float)(amplitude*sin(6.283185307179586*1000*i/s->rate));
        float pair[2]={x,x*.5f};
        level_process(s,pair,1,1);
        assert(fabs(pair[0])<=.97001 && pair[0]==2*pair[1]);
        sum+=pair[0]*pair[0];
    }
    return 10*log10(sum/frames+1e-20);
}

int main(void) {
    unsigned rates[]={44100,48000,96000};
    for (unsigned i=0;i<sizeof rates/sizeof *rates;i++) {
        unsigned rate=rates[i];
        TrackLevel s;
        level_setup(&s,rate,2);
        double start=tone(&s,.75,100);
        tone(&s,.75,1900);
        double steady=tone(&s,.75,1000);
        assert(fabs(start-steady)<3.5);

        level_setup(&s,rate,2);
        tone(&s,.018,4000);
        double drop=tone(&s,.54,100);
        tone(&s,.54,2900);
        double sustained=tone(&s,.54,1000);
        assert(fabs(drop-sustained)<3.5);
        tone(&s,.09,14000);
        assert(fabs(tone(&s,.54,100)-sustained)<3.5);

        level_setup(&s,rate,2);
        tone(&s,.1,6000);
        double before=tone(&s,.1,1000);
        tone(&s,.85,100);
        tone(&s,.1,500);
        assert(fabs(tone(&s,.1,1000)-before)<.5);
        assert(tone(&s,0,500)<-180);
        float bypass[2]={.98f,-.2f};
        level_process(&s,bypass,1,0);
        assert(bypass[0]==.98f && bypass[1]==-.2f);
        assert(fabs(tone(&s,.75,100)-start)<.01);
        printf("PASS transitions %u Hz: first 100 ms vs steady, start %.2f dB, chorus %.2f dB, hit recovery, reset\n",
               rate,start-steady,drop-sustained);
    }
}
