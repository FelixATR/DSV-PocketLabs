#!/usr/bin/env python3
"""
Pure-Python sigrokdecode (API v3) runtime bridge for DSV-PocketLabs.

Runs unmodified upstream Python protocol decoders from
`sigrokproject/libsigrokdecode/decoders/*/pd.py` directly on Python 3 without
needing to compile C libsigrokdecode/glib bindings.

Protocol:
  --list <decoders_dir>     Prints JSON catalog of available logic decoders.
  --worker <decoders_dir>   Persistent JSON-lines worker reading decode
                            requests from stdin and emitting JSON results.
"""

from __future__ import annotations

import bisect
import importlib
import json
import os
import sys
import types
from typing import Any, Dict, List, Optional, Tuple


# --- Upstream sigrokdecode API v3 shim module ---

OUTPUT_ANN = 10000
OUTPUT_PYTHON = 10001
OUTPUT_BINARY = 10002
OUTPUT_META = 10003
SRD_CONF_SAMPLERATE = 20000


class _EdgeChannel:
    """Fast edge-list representation of a single digital channel."""

    __slots__ = ("initial", "edges", "n")

    def __init__(self, initial: int, edges: List[int]) -> None:
        self.initial = 1 if initial else 0
        self.edges = edges
        self.n = len(edges)

    def value_at(self, sample: int) -> int:
        # Number of edges with edge_pos <= sample flips initial value
        idx = bisect.bisect_right(self.edges, sample)
        return self.initial ^ (idx & 1)

    def state_at(self, sample: int) -> Tuple[int, int]:
        """Returns (prev_val, cur_val) at `sample` (prev_val == cur_val at 0)."""
        if sample <= 0:
            return (self.initial, self.initial)
        idx = bisect.bisect_right(self.edges, sample)
        cur = self.initial ^ (idx & 1)
        if idx > 0 and self.edges[idx - 1] == sample:
            prev = cur ^ 1
        else:
            prev = cur
        return (prev, cur)

    def next_edge_after(self, sample: int) -> Optional[int]:
        idx = bisect.bisect_right(self.edges, sample)
        if idx < self.n:
            return self.edges[idx]
        return None


def _match_pin_cond(cond: str, prev: int, cur: int, has_prev: bool) -> bool:
    if cond == "l":
        return cur == 0
    if cond == "h":
        return cur == 1
    if cond == "r":
        return has_prev and prev == 0 and cur == 1
    if cond == "f":
        return has_prev and prev == 1 and cur == 0
    if cond == "e":
        return has_prev and prev != cur
    if cond == "s":
        return (not has_prev) or (prev == cur)
    return True


class Decoder:
    """Drop-in pure-Python base class matching `sigrokdecode.Decoder` (v3)."""

    api_version = 3
    channels: Tuple[Dict[str, Any], ...] = ()
    optional_channels: Tuple[Dict[str, Any], ...] = ()
    options: Tuple[Dict[str, Any], ...] = ()
    annotations: Tuple[Tuple[str, str], ...] = ()
    annotation_rows: Tuple[Tuple[str, str, Tuple[int, ...]], ...] = ()

    def __init__(self) -> None:
        self.samplenum: int = 0
        self.matched: Tuple[bool, ...] = ()
        self.options: Dict[str, Any] = {}
        self._srd_channels: List[Optional[_EdgeChannel]] = []
        self._srd_num_samples: int = 0
        self._srd_started: bool = False
        self._srd_next_out_id: int = 1
        self._srd_out_types: Dict[int, int] = {}
        self._srd_annotations: List[Tuple[int, int, int, List[str]]] = []

    def _srd_bind(
        self,
        channels: List[Optional[_EdgeChannel]],
        num_samples: int,
        options: Dict[str, Any],
    ) -> None:
        self._srd_channels = channels
        self._srd_num_samples = num_samples
        self._srd_started = False
        self._srd_next_out_id = 1
        self._srd_out_types = {}
        self._srd_annotations = []
        self.samplenum = 0
        self.matched = ()

        merged: Dict[str, Any] = {}
        for opt in getattr(type(self), "options", ()):
            merged[opt["id"]] = opt.get("default")
        for k, v in options.items():
            if k in merged and merged[k] is not None:
                default_val = merged[k]
                if isinstance(default_val, int) and not isinstance(default_val, bool):
                    try:
                        v = int(v)
                    except (TypeError, ValueError):
                        pass
                elif isinstance(default_val, float):
                    try:
                        v = float(v)
                    except (TypeError, ValueError):
                        pass
            merged[k] = v
        self.options = merged

    def has_channel(self, index: int) -> bool:
        return 0 <= index < len(self._srd_channels) and self._srd_channels[index] is not None

    def register(self, output_type: int, proto_id: Any = None, meta: Any = None) -> int:
        out_id = self._srd_next_out_id
        self._srd_next_out_id += 1
        self._srd_out_types[out_id] = output_type
        return out_id

    def put(self, startsample: int, endsample: int, output_id: int, data: Any) -> None:
        if self._srd_out_types.get(output_id) != OUTPUT_ANN:
            return
        if not isinstance(data, (list, tuple)) or len(data) < 2:
            return
        ann_cls = int(data[0])
        raw_texts = data[1]
        if isinstance(raw_texts, str):
            texts = [raw_texts]
        else:
            texts = [str(t) for t in raw_texts]
        if texts:
            self._srd_annotations.append((int(startsample), int(endsample), ann_cls, texts))

    def _pins_at(self, sample: int) -> Tuple[Optional[int], ...]:
        return tuple(
            ch.value_at(sample) if ch is not None else None
            for ch in self._srd_channels
        )

    def _eval_cond_dict(self, cond: Dict[Any, Any], sample: int, has_prev: bool) -> bool:
        for key, want in cond.items():
            if key == "skip":
                return False
            idx = int(key)
            if idx < 0 or idx >= len(self._srd_channels):
                return False
            ch = self._srd_channels[idx]
            if ch is None:
                return False
            prev, cur = ch.state_at(sample)
            if not _match_pin_cond(want, prev, cur, has_prev):
                return False
        return True

    def wait(self, conds: Any = None) -> Tuple[Optional[int], ...]:
        if conds is None or conds == {} or conds == []:
            cond_list: List[Dict[Any, Any]] = [{}]
        elif isinstance(conds, dict):
            cond_list = [conds]
        else:
            cond_list = list(conds)

        if not self._srd_started:
            self._srd_started = True
            cur_sample = 0
            # Handle wait({}) on sample 0 cleanly
            if len(cond_list) == 1 and len(cond_list[0]) == 0:
                if self._srd_num_samples <= 0:
                    raise EOFError
                self.samplenum = 0
                self.matched = (True,)
                return self._pins_at(0)
        else:
            cur_sample = self.samplenum + 1

        if cur_sample >= self._srd_num_samples:
            raise EOFError

        # Check for any skip conditions (absolute target sample)
        skip_targets: Dict[int, int] = {}
        for i, c in enumerate(cond_list):
            if "skip" in c:
                skip_n = int(c["skip"])
                target = (self.samplenum + skip_n) if self._srd_started else skip_n
                skip_targets[i] = max(cur_sample, target)

        # Collect all channel indices referenced by conditions for fast edge-jumping
        referenced_chs = set()
        needs_sample_step = False
        for c in cond_list:
            if len(c) == 0:
                needs_sample_step = True
            for k, v in c.items():
                if k == "skip":
                    continue
                referenced_chs.add(int(k))
                if v == "s":
                    needs_sample_step = True

        s = cur_sample
        while s < self._srd_num_samples:
            has_prev = s > 0
            matches: List[bool] = []
            any_match = False
            for i, c in enumerate(cond_list):
                if i in skip_targets:
                    ok = s >= skip_targets[i]
                else:
                    ok = self._eval_cond_dict(c, s, has_prev)
                matches.append(ok)
                if ok:
                    any_match = True

            if any_match:
                self.samplenum = s
                self.matched = tuple(matches)
                return self._pins_at(s)

            if needs_sample_step:
                s += 1
                continue

            # Fast-forward to the earliest upcoming edge or skip target
            next_s: Optional[int] = None
            for target in skip_targets.values():
                if target > s and (next_s is None or target < next_s):
                    next_s = target
            for ch_idx in referenced_chs:
                if 0 <= ch_idx < len(self._srd_channels):
                    ch = self._srd_channels[ch_idx]
                    if ch is not None:
                        edge = ch.next_edge_after(s)
                        if edge is not None and (next_s is None or edge < next_s):
                            next_s = edge
            if next_s is None or next_s >= self._srd_num_samples:
                raise EOFError
            s = next_s

        raise EOFError


def _install_shim_module() -> None:
    mod = types.ModuleType("sigrokdecode")
    mod.Decoder = Decoder  # type: ignore[attr-defined]
    mod.OUTPUT_ANN = OUTPUT_ANN  # type: ignore[attr-defined]
    mod.OUTPUT_PYTHON = OUTPUT_PYTHON  # type: ignore[attr-defined]
    mod.OUTPUT_BINARY = OUTPUT_BINARY  # type: ignore[attr-defined]
    mod.OUTPUT_META = OUTPUT_META  # type: ignore[attr-defined]
    mod.SRD_CONF_SAMPLERATE = SRD_CONF_SAMPLERATE  # type: ignore[attr-defined]
    sys.modules["sigrokdecode"] = mod


_DECODER_CACHE: Dict[str, Any] = {}


def _load_decoder_class(decoders_dir: str, decoder_id: str) -> Any:
    if decoder_id in _DECODER_CACHE:
        return _DECODER_CACHE[decoder_id]
    if decoders_dir not in sys.path:
        sys.path.insert(0, decoders_dir)
    mod = importlib.import_module(f"{decoder_id}.pd")
    cls = getattr(mod, "Decoder")
    _DECODER_CACHE[decoder_id] = cls
    return cls


def list_logic_decoders(decoders_dir: str) -> List[Dict[str, Any]]:
    if not os.path.isdir(decoders_dir):
        return []
    if decoders_dir not in sys.path:
        sys.path.insert(0, decoders_dir)

    catalog: List[Dict[str, Any]] = []
    for entry in sorted(os.listdir(decoders_dir)):
        if entry == "common" or entry.startswith("."):
            continue
        pd_path = os.path.join(decoders_dir, entry, "pd.py")
        if not os.path.isfile(pd_path):
            continue
        try:
            cls = _load_decoder_class(decoders_dir, entry)
            inputs = list(getattr(cls, "inputs", ()))
            if "logic" not in inputs:
                continue
            channels = [
                {"id": c["id"], "name": c.get("name", c["id"]), "desc": c.get("desc", ""), "optional": False}
                for c in getattr(cls, "channels", ())
            ]
            optional_channels = [
                {"id": c["id"], "name": c.get("name", c["id"]), "desc": c.get("desc", ""), "optional": True}
                for c in getattr(cls, "optional_channels", ())
            ]
            options = [
                {
                    "id": o["id"],
                    "desc": o.get("desc", o["id"]),
                    "default": o.get("default"),
                    "values": list(o["values"]) if "values" in o else None,
                }
                for o in getattr(cls, "options", ())
            ]
            catalog.append(
                {
                    "id": getattr(cls, "id", entry),
                    "name": getattr(cls, "name", entry),
                    "longname": getattr(cls, "longname", entry),
                    "desc": getattr(cls, "desc", ""),
                    "channels": channels + optional_channels,
                    "options": options,
                }
            )
        except Exception:
            continue
    return catalog


def run_decode_request(decoders_dir: str, req: Dict[str, Any]) -> Dict[str, Any]:
    decoder_id = str(req["decoder_id"])
    sample_rate_hz = int(req.get("sample_rate_hz", 100_000_000))
    num_samples = int(req.get("num_samples", 0))
    ch_data: Dict[str, Dict[str, Any]] = req.get("channels", {})
    options: Dict[str, Any] = req.get("options", {})
    max_annotations = int(req.get("max_annotations", 600))

    cls = _load_decoder_class(decoders_dir, decoder_id)
    all_ch_defs = list(getattr(cls, "channels", ())) + list(
        getattr(cls, "optional_channels", ())
    )

    bound_channels: List[Optional[_EdgeChannel]] = []
    for cdef in all_ch_defs:
        cid = cdef["id"]
        if cid in ch_data and ch_data[cid] is not None:
            raw = ch_data[cid]
            bound_channels.append(
                _EdgeChannel(int(raw.get("initial", 0)), [int(e) for e in raw.get("edges", [])])
            )
        else:
            bound_channels.append(None)

    dec = cls()
    dec._srd_bind(bound_channels, num_samples, options)
    if hasattr(dec, "metadata"):
        dec.metadata(SRD_CONF_SAMPLERATE, sample_rate_hz)
    if hasattr(dec, "start"):
        dec.start()

    error_msg: Optional[str] = None
    try:
        dec.decode()
    except EOFError:
        pass
    except Exception as exc:
        error_msg = str(exc)

    # Group annotations by annotation_rows (filtering out noisy bit-level rows when higher-level rows exist)
    ann_rows_def = list(getattr(cls, "annotation_rows", ()))
    if not ann_rows_def:
        ann_defs = list(getattr(cls, "annotations", ()))
        ann_rows_def = [("all", getattr(cls, "name", decoder_id), tuple(range(len(ann_defs))))]

    include_bits = bool(req.get("include_bits", False))
    rows_out: List[Dict[str, Any]] = []
    for row_id, row_label, cls_indices in ann_rows_def:
        if not include_bits and (row_id.endswith("-bits") or row_id == "bits"):
            continue
        cls_set = set(cls_indices)
        anns = []
        for ss, es, a_cls, texts in dec._srd_annotations:
            if a_cls in cls_set:
                anns.append(
                    {
                        "ss": ss,
                        "es": max(es, ss + 1),
                        "cls": a_cls,
                        "text": texts[0],
                        "short_text": texts[-1],
                    }
                )
                if len(anns) >= max_annotations:
                    break
        if anns:
            rows_out.append({"id": row_id, "label": row_label, "annotations": anns})

    return {
        "decoder_id": decoder_id,
        "name": getattr(cls, "name", decoder_id),
        "rows": rows_out,
        "error": error_msg,
    }


def main() -> None:
    _install_shim_module()
    if len(sys.argv) < 3:
        sys.stderr.write("Usage: srd_runner.py <--list|--worker> <decoders_dir>\n")
        sys.exit(2)

    mode = sys.argv[1]
    decoders_dir = sys.argv[2]

    if mode == "--list":
        print(json.dumps(list_logic_decoders(decoders_dir)))
        return

    if mode == "--worker":
        for line in sys.stdin:
            line = line.strip()
            if not line:
                continue
            try:
                req = json.loads(line)
                if req.get("cmd") == "list":
                    resp = {"ok": True, "decoders": list_logic_decoders(decoders_dir)}
                else:
                    resp = {"ok": True, "result": run_decode_request(decoders_dir, req)}
            except Exception as exc:
                resp = {"ok": False, "error": str(exc)}
            sys.stdout.write(json.dumps(resp) + "\n")
            sys.stdout.flush()
        return

    sys.stderr.write(f"Unknown mode: {mode}\n")
    sys.exit(2)


if __name__ == "__main__":
    main()
