"""Exercise the native leveler in the installed Flatpak without an audio device."""
import array
import math
import sys
sys.path.insert(0, "/app/lib/lunora")
from player import Gst


def check(rate, amplitude, enabled, intro=False):
    pipeline = Gst.parse_launch(
        f"appsrc name=src format=time caps=audio/x-raw,format=F32LE,channels=2,rate={rate},layout=interleaved "
        "! lunorastudio name=studio ! appsink name=sink sync=false")
    try:
        pipeline.get_by_name("studio").set_property("normalize", enabled)
        pipeline.set_state(Gst.State.PLAYING)
        samples = array.array("f", [0.]) * (rate*6)
        for i in range(rate*2):
            scale = .05 if intro and i<rate else 1
            x = scale*amplitude*math.sin(math.tau*1000*i/rate)
            samples[2*i],samples[2*i+1] = x,x/2
        samples[rate*4]=1
        data = Gst.Buffer.new_wrapped(samples.tobytes())
        data.pts, data.duration = 0, 3*Gst.SECOND
        assert pipeline.get_by_name("src").emit("push-buffer",data)==Gst.FlowReturn.OK
        sample = pipeline.get_by_name("sink").emit("try-pull-sample",5*Gst.SECOND)
        assert sample
        buf=sample.get_buffer()
        output=array.array("f",buf.extract_dup(0,buf.get_size()))
        if enabled:
            assert max(map(abs,output))<=.97001
        else:
            assert samples==output
        assert not any(output[rate*4+1:])
        assert all(abs(output[i]-2*output[i+1])<.00001 for i in range(0,rate*4,2))
        if intro:
            tail = output[rate*3:rate*4:2]
            assert math.sqrt(sum(x*x for x in tail)/len(tail)) < .20
        return math.sqrt(sum(x*x for x in output[rate*2:rate*4:2])/rate)
    finally:
        pipeline.set_state(Gst.State.NULL)


for rate in (44100,48000):
    check(rate,.35,False)
    check(rate,.36,True,intro=True)
    quiet=check(rate,.09,True)
    loud=check(rate,.36,True)
    delta=abs(20*math.log10(quiet/loud))
    assert delta<.5 and .09<loud<.14,(quiet,loud)
    print(f"PASS level {rate} Hz, 12.04 dB to {delta:.3f} dB, linked stereo, silence, peak and bypass")
