"""Dependency-light tests for speech worker protocol and timestamp mapping."""
import importlib.util
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch
import numpy as np

spec = importlib.util.spec_from_file_location("sherpa_worker", Path(__file__).resolve().parents[1] / "runtime" / "sherpa_worker.py")
worker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(worker)

class Stream:
    def __init__(self): self.chunks = []; self.finished = False
    def accept_waveform(self, rate, samples):
        assert rate == 16000
        self.chunks.append(samples.copy())
    def input_finished(self): self.finished = True

class Engine:
    def __init__(self): self.streams = []
    def create_stream(self):
        s = Stream()
        self.streams.append(s)
        return s
    def is_ready(self, stream): return False
    def get_result(self, stream): return str(len(stream.chunks))
    def is_endpoint(self, stream): return len(stream.chunks) >= 2

class AdvancedTest(unittest.TestCase):
    def test_incremental_stream(self):
        engine = Engine()
        stream = worker.NativeStream(engine)
        self.assertFalse(stream.update({"op":"audio","pcm":[42]*1600})["final"])
        self.assertTrue(stream.update({"op":"audio","pcm":[43]*1600})["final"])
        self.assertEqual([len(c) for c in engine.streams[0].chunks], [1600,1600])
        self.assertEqual(len(engine.streams), 2)
        self.assertFalse(stream.update({"op":"audio","pcm":[44]*1600})["final"])
        self.assertTrue(stream.update({"op":"commit"})["final"])
        self.assertTrue(engine.streams[1].finished)
        self.assertEqual(len(engine.streams), 3)
    def test_invalid_pcm(self):
        stream = worker.NativeStream(Engine())
        for value in ([], [32768], [1]*3201, [0.1]):
            with self.assertRaises(ValueError):
                stream.update({"op":"audio","pcm":value})
    def test_diarization_cluster_labels_and_bounds(self):
        items = [SimpleNamespace(start=-1,end=1,speaker=0),SimpleNamespace(start=1,end=4,speaker=1)]
        engine = SimpleNamespace(sample_rate=16000,process=lambda _:SimpleNamespace(sort_by_start_time=lambda:items))
        with patch.object(worker,"read_pcm",return_value=(16000,np.zeros(32000))):
            result = worker.diarize(engine,"dummy.wav")
        self.assertEqual(result["speaker_count"],2)
        self.assertEqual(result["segments"],[{"start":0.0,"end":1.0,"speaker":"speaker_00"},{"start":1.0,"end":2.0,"speaker":"speaker_01"}])

if __name__ == "__main__":
    unittest.main()
