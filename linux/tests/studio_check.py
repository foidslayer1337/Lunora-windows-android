"""Check the installed filter with an impulse at each Windows test rate."""
import array
import math
from pathlib import Path
import sys
sys.path.insert(0, "/app/lib/lunora")
from player import Gst
from library import STUDIO_PRESETS


def response(rate, gains):
    pipeline = Gst.parse_launch(
        f"appsrc name=src format=time caps=audio/x-raw,format=F32LE,channels=2,rate={rate},layout=interleaved "
        "! lunorastudio name=studio ! appsink name=sink sync=false")
    try:
        pipeline.get_by_name("studio").set_property("gains", ",".join(map(str,gains)))
        pipeline.set_state(Gst.State.PLAYING)
        samples = array.array("f", [0.]) * (rate*2)
        samples[0] = 1
        data = Gst.Buffer.new_wrapped(samples.tobytes())
        data.pts, data.duration = 0, Gst.SECOND
        assert pipeline.get_by_name("src").emit("push-buffer",data)==Gst.FlowReturn.OK
        sample = pipeline.get_by_name("sink").emit("try-pull-sample",5*Gst.SECOND)
        assert sample, "No samples from the installed Studio filter"
        output = array.array("f",sample.get_buffer().extract_dup(0,len(samples)*4))
        assert not any(output[1::2]), "Stereo crosstalk"
        return output[::2]
    finally:
        pipeline.set_state(Gst.State.NULL)


def level(samples, hz, rate):
    # Goertzel DFT of the impulse response.
    coeff=2*math.cos(math.tau*hz/rate)
    x=y=0.
    for sample in samples:
        x,y=sample+coeff*x-y,x
    return 10*math.log10(x*x+y*y-coeff*x*y)


# Windows 2.4.0 measurement run 49380764118. Values are changes in dB
# relative to the six-knob reference expanded to the same ten ISO frequencies.
for line in Path(__file__).with_name("windows-response.txt").read_text().splitlines():
    rate, *measurements = line.split()
    rate=int(rate)
    bypass=response(rate,[0]*10)
    assert bypass[0]==1 and not any(bypass[1:])
    ref=response(rate,STUDIO_PRESETS["Wzorzec C"])
    old=response(rate,[12,12,10,-4,-4,0,-6,-6,12,12])
    errors=[]
    for point in measurements:
        hz,target=point.split(":")
        # Classic Windows used 12 dB trim. Studio uses the measured peak
        # of 13.83585 dB for this particular comparison curve.
        delta=level(ref,float(hz),rate)-level(old,float(hz),rate)-(13.83585-12)
        errors.append(delta-float(target))
    assert len(errors)==136 and max(map(abs,errors))<.05
    print(f"PASS Studio C {rate} Hz, stereo isolation, bypass, {len(errors)} frequencies, "
          f"max Windows difference {max(map(abs,errors)):.5f} dB")
