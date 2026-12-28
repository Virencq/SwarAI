"""Measure real HTTP TTS first-audio and total latency with fixed call prompts.
Run on the target host after starting the warmed API; no paid services used.
"""
import argparse
import json
import math
import os
from pathlib import Path
import statistics
import time
import urllib.error
import urllib.request
import wave
import io

ROOT = Path(__file__).resolve().parents[1]
CORPUS = json.loads((ROOT / "tests/fixtures/multilingual_tts.json").read_text(encoding="utf-8"))


def summarize(values):
    ordered = sorted(values)
    return {"p50_ms": round(statistics.median(ordered), 1),
            "p95_ms": round(ordered[math.ceil(len(ordered)*.95)-1], 1)}


def measure(base, api_key, text, lang, voice, streaming, rate):
    params = {"model":"swarai-tts","input":text,"language":lang,"voice":voice,
              "response_format":"pcm" if streaming else "wav","stream":streaming}
    if streaming:
        params["sample_rate"] = rate
    headers = {"Content-Type":"application/json"}
    if api_key:
        headers["Authorization"] = "Bearer "+api_key
    req = urllib.request.Request(base.rstrip("/")+"/v1/audio/speech",
                                 data=json.dumps(params).encode("utf-8"), headers=headers)
    start = time.perf_counter()
    with urllib.request.urlopen(req, timeout=180) as res:
        first = res.read(320)
        if not first:
            raise RuntimeError("No first audio bytes")
        first_ms = (time.perf_counter()-start)*1000
        audio = first+res.read(25*1024*1024)
        total_ms = (time.perf_counter()-start)*1000
        selected = res.headers.get("x-swarai-language")
        engine = res.headers.get("x-swarai-engine")
    if streaming:
        if len(audio)%2 or len(audio) > rate*2*600:
            raise RuntimeError("Invalid PCM size")
        duration = len(audio)/(2*rate)
    else:
        with wave.open(io.BytesIO(audio),"rb") as wav:
            if wav.getsampwidth()!=2 or not wav.getnframes():
                raise RuntimeError("Invalid WAV output")
            duration = wav.getnframes()/wav.getframerate()
    return {"selected_language":selected,"engine":engine,"first_audio_ms":round(first_ms,1),
            "total_ms":round(total_ms,1),"audio_seconds":round(duration,3),"rtf":round(total_ms/1000/duration,3)}


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--base",default="http://127.0.0.1:8787")
    parser.add_argument("--languages",nargs="+",choices=CORPUS.keys(),default=list(CORPUS))
    parser.add_argument("--voices",nargs="+",default=["charvi","satvik"])
    parser.add_argument("--repeats",type=int,default=3)
    parser.add_argument("--wav",action="store_true",help="benchmark legacy complete WAV instead of streaming PCM")
    parser.add_argument("--rate",type=int,default=8000)
    parser.add_argument("--out",type=Path)
    args=parser.parse_args()
    if not 1<=args.repeats<=100 or not 8000<=args.rate<=48000:
        parser.error("invalid repeats or PCM rate")
    key=os.environ.get("SWARAI_API_KEY","")
    rows=[]
    for _ in range(args.repeats):
        for lang in args.languages:
            for voice in args.voices:
                try:
                    result=measure(args.base,key,CORPUS[lang],"ta" if lang=="ta-en" else lang,voice,not args.wav,args.rate)
                    rows.append(dict(language=lang,voice=voice,**result))
                except urllib.error.HTTPError as exc:
                    rows.append(dict(language=lang,voice=voice,error=f"HTTP {exc.code}"))
                except Exception as exc:
                    rows.append(dict(language=lang,voice=voice,error=type(exc).__name__))
    summary={}
    for lang in args.languages:
        group=[r for r in rows if r["language"]==lang]
        valid=[r for r in group if "error" not in r]
        summary[lang]={"requests":len(group),"errors":len(group)-len(valid)}
        if valid:
            summary[lang].update(first_audio=summarize([r["first_audio_ms"] for r in valid]),
                                 total=summarize([r["total_ms"] for r in valid]),
                                 median_rtf=statistics.median(r["rtf"] for r in valid))
    report={"mode":"wav" if args.wav else "pcm_stream","sample_rate":None if args.wav else args.rate,
            "summary":summary,"samples":rows}
    encoded=json.dumps(report,indent=2)
    print(encoded)
    if args.out:
        args.out.write_text(encoded+"\n",encoding="utf-8")
    return int(any("error" in row for row in rows))


if __name__=="__main__":
    raise SystemExit(main())
