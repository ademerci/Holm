#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C

usage() {
  cat <<'EOF'
Usage: tools/measure-footprint.sh [OPTIONS]

Measures Linux Xvfb startup time, memory footprint, CPU usage, and threads for
Holm (Rust and/or C# binaries) in an isolated environment.

Options:
  --bin <path>           Path to binary under test (default: target/release/holm-app
                         when neither --bin nor --csharp-bin is supplied)
  --csharp-bin <path>    Optional C# binary path (paired with --bin or standalone)
  --label <name>         Override primary variant label
  --warmup <sec>         Warmup duration in seconds (integer >= 0, default: 25)
  --sample <sec>         Idle sample duration in seconds (integer >= 1, default: 45)
  --rounds <n>           Number of measured rounds per variant (integer >= 1, default: 1)
  --throwaway-warmup     Run 1 unrecorded warmup pass per variant before Round 1
  --cpu                  Pass HOLM_CPU=1 to child process
  --gpu                  Pass HOLM_GPU=1 to child process (cannot combine with --cpu)
  --env KEY=VAL          Pass extra environment variable to child process (repeatable)
  --json <path>          Write JSON report to <path>
  --markdown <path>      Write Markdown summary table to <path>
  -h, --help             Show this help message and exit
EOF
}

die_usage() {
  echo "error: $*" >&2
  exit 2
}

die_runtime() {
  echo "error: $*" >&2
  exit 1
}

BIN_PATH=""
CSHARP_BIN_PATH=""
LABEL=""
WARMUP_SEC=25
SAMPLE_SEC=45
ROUNDS=1
THROWAWAY_WARMUP=0
USE_CPU=0
USE_GPU=0
JSON_PATH=""
MARKDOWN_PATH=""
declare -a EXTRA_ENV=()

need_arg() {
  local flag="$1"
  local remaining="$2"
  if (( remaining < 2 )); then
    die_usage "option '$flag' requires an argument"
  fi
}

is_uint() {
  [[ "$1" =~ ^[0-9]+$ ]]
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    -h|--help)
      usage
      exit 0
      ;;
    --bin)
      need_arg "$1" "$#"
      BIN_PATH="$2"
      shift 2
      ;;
    --bin=*)
      BIN_PATH="${1#*=}"
      shift
      ;;
    --csharp-bin)
      need_arg "$1" "$#"
      CSHARP_BIN_PATH="$2"
      shift 2
      ;;
    --csharp-bin=*)
      CSHARP_BIN_PATH="${1#*=}"
      shift
      ;;
    --label)
      need_arg "$1" "$#"
      LABEL="$2"
      shift 2
      ;;
    --label=*)
      LABEL="${1#*=}"
      shift
      ;;
    --warmup)
      need_arg "$1" "$#"
      WARMUP_SEC="$2"
      shift 2
      ;;
    --warmup=*)
      WARMUP_SEC="${1#*=}"
      shift
      ;;
    --sample)
      need_arg "$1" "$#"
      SAMPLE_SEC="$2"
      shift 2
      ;;
    --sample=*)
      SAMPLE_SEC="${1#*=}"
      shift
      ;;
    --rounds)
      need_arg "$1" "$#"
      ROUNDS="$2"
      shift 2
      ;;
    --rounds=*)
      ROUNDS="${1#*=}"
      shift
      ;;
    --throwaway-warmup)
      THROWAWAY_WARMUP=1
      shift
      ;;
    --cpu)
      USE_CPU=1
      shift
      ;;
    --gpu)
      USE_GPU=1
      shift
      ;;
    --env)
      need_arg "$1" "$#"
      kv="$2"
      [[ "$kv" == *=* ]] || die_usage "--env must be KEY=VAL (got '$kv')"
      key="${kv%%=*}"
      [[ "$key" =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]] || die_usage "invalid environment variable name '$key'"
      EXTRA_ENV+=("$kv")
      shift 2
      ;;
    --env=*)
      kv="${1#*=}"
      [[ "$kv" == *=* ]] || die_usage "--env must be KEY=VAL (got '$kv')"
      key="${kv%%=*}"
      [[ "$key" =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]] || die_usage "invalid environment variable name '$key'"
      EXTRA_ENV+=("$kv")
      shift
      ;;
    --json)
      need_arg "$1" "$#"
      JSON_PATH="$2"
      [[ -n "$JSON_PATH" ]] || die_usage "--json path must not be empty"
      shift 2
      ;;
    --json=*)
      JSON_PATH="${1#*=}"
      [[ -n "$JSON_PATH" ]] || die_usage "--json path must not be empty"
      shift
      ;;
    --markdown)
      need_arg "$1" "$#"
      MARKDOWN_PATH="$2"
      [[ -n "$MARKDOWN_PATH" ]] || die_usage "--markdown path must not be empty"
      shift 2
      ;;
    --markdown=*)
      MARKDOWN_PATH="${1#*=}"
      [[ -n "$MARKDOWN_PATH" ]] || die_usage "--markdown path must not be empty"
      shift
      ;;
    *)
      die_usage "unknown option '$1'"
      ;;
  esac
done

if (( USE_CPU && USE_GPU )); then
  die_usage "--cpu and --gpu cannot both be specified"
fi

is_uint "$WARMUP_SEC" || die_usage "--warmup must be an integer >= 0 (got '$WARMUP_SEC')"
is_uint "$SAMPLE_SEC" && (( SAMPLE_SEC >= 1 )) || die_usage "--sample must be an integer >= 1 (got '$SAMPLE_SEC')"
is_uint "$ROUNDS" && (( ROUNDS >= 1 )) || die_usage "--rounds must be an integer >= 1 (got '$ROUNDS')"

if [[ -z "$BIN_PATH" && -z "$CSHARP_BIN_PATH" ]]; then
  BIN_PATH="target/release/holm-app"
fi

if (( USE_CPU )); then
  EXTRA_ENV=("HOLM_CPU=1" ${EXTRA_ENV[@]+"${EXTRA_ENV[@]}"})
elif (( USE_GPU )); then
  EXTRA_ENV=("HOLM_GPU=1" ${EXTRA_ENV[@]+"${EXTRA_ENV[@]}"})
fi

RENDER_MODE="auto"
for kv in ${EXTRA_ENV[@]+"${EXTRA_ENV[@]}"}; do
  case "$kv" in
    HOLM_GPU=1) RENDER_MODE="gpu" ;;
    HOLM_CPU=1) if [[ "$RENDER_MODE" != "gpu" ]]; then RENDER_MODE="cpu"; fi ;;
  esac
done

mode_display() {
  case "$1" in
    cpu) echo "CPU" ;;
    gpu) echo "GPU" ;;
    *) echo "Auto" ;;
  esac
}

for cmd in Xvfb xwininfo awk python3 getconf stat date; do
  command -v "$cmd" >/dev/null 2>&1 || die_runtime "required tool '$cmd' not found in PATH"
done

declare -a VARIANT_BINS=()
declare -a VARIANT_LABELS=()
declare -a VARIANT_MODES=()

validate_bin() {
  local p="$1"
  [[ -n "$p" ]] || die_usage "binary path cannot be empty"
  [[ -f "$p" ]] || die_usage "binary does not exist or is not a regular file: '$p'"
  [[ -x "$p" ]] || die_usage "binary is not executable: '$p'"
}

rust_mode="$RENDER_MODE"
csharp_mode="$RENDER_MODE"
if [[ "$csharp_mode" == "auto" ]]; then
  csharp_mode="cpu"
fi

if [[ -n "$BIN_PATH" && -n "$CSHARP_BIN_PATH" ]]; then
  validate_bin "$BIN_PATH"
  validate_bin "$CSHARP_BIN_PATH"
  lbl1="${LABEL:-$(basename "$BIN_PATH")}"
  if [[ -z "$LABEL" && "$rust_mode" != "auto" ]]; then
    lbl1="${lbl1} ($(mode_display "$rust_mode"))"
  fi
  lbl2="$(basename "$CSHARP_BIN_PATH")"
  if [[ "$lbl1" == "$lbl2" ]]; then
    lbl2="${lbl2} (csharp, $(mode_display "$csharp_mode"))"
  else
    lbl2="${lbl2} ($(mode_display "$csharp_mode"))"
  fi
  VARIANT_BINS+=("$(realpath "$BIN_PATH")" "$(realpath "$CSHARP_BIN_PATH")")
  VARIANT_LABELS+=("$lbl1" "$lbl2")
  VARIANT_MODES+=("$(mode_display "$rust_mode")" "$(mode_display "$csharp_mode")")
elif [[ -n "$BIN_PATH" ]]; then
  validate_bin "$BIN_PATH"
  lbl1="${LABEL:-$(basename "$BIN_PATH")}"
  if [[ -z "$LABEL" && "$rust_mode" != "auto" ]]; then
    lbl1="${lbl1} ($(mode_display "$rust_mode"))"
  fi
  VARIANT_BINS+=("$(realpath "$BIN_PATH")")
  VARIANT_LABELS+=("$lbl1")
  VARIANT_MODES+=("$(mode_display "$rust_mode")")
else
  validate_bin "$CSHARP_BIN_PATH"
  lbl1="${LABEL:-$(basename "$CSHARP_BIN_PATH")}"
  if [[ -z "$LABEL" ]]; then
    lbl1="${lbl1} ($(mode_display "$csharp_mode"))"
  fi
  VARIANT_BINS+=("$(realpath "$CSHARP_BIN_PATH")")
  VARIANT_LABELS+=("$lbl1")
  VARIANT_MODES+=("$(mode_display "$csharp_mode")")
fi

APP_PID=""
XVFB_PID=""
XVFB_DISP=""
SLEEP_PID=""
WORK_DIR=""
CLEANUP_DONE=0

interruptible_sleep() {
  local secs="$1"
  if [[ "$secs" =~ ^[0-9]+$ ]] && (( secs <= 0 )); then
    return 0
  fi
  sleep "$secs" &
  SLEEP_PID=$!
  wait "$SLEEP_PID" 2>/dev/null || true
  SLEEP_PID=""
}

stop_proc() {
  local pid="${1:-}"
  local max_ticks="${2:-50}"
  if [[ -z "$pid" ]]; then
    return 0
  fi
  if kill -0 "$pid" 2>/dev/null; then
    kill -TERM "$pid" 2>/dev/null || true
    local i=0
    while (( i < max_ticks )); do
      if ! kill -0 "$pid" 2>/dev/null; then
        break
      fi
      sleep 0.1
      i=$(( i + 1 ))
    done
    if kill -0 "$pid" 2>/dev/null; then
      kill -KILL "$pid" 2>/dev/null || true
    fi
  fi
  wait "$pid" 2>/dev/null || true
}

cleanup() {
  local exit_code="${1:-0}"
  if (( CLEANUP_DONE )); then
    return
  fi
  CLEANUP_DONE=1
  trap - EXIT INT TERM HUP
  if [[ -n "$SLEEP_PID" ]]; then
    if kill -0 "$SLEEP_PID" 2>/dev/null; then
      kill -TERM "$SLEEP_PID" 2>/dev/null || true
      kill -KILL "$SLEEP_PID" 2>/dev/null || true
    fi
    wait "$SLEEP_PID" 2>/dev/null || true
    SLEEP_PID=""
  fi
  stop_proc "$APP_PID" 50
  APP_PID=""
  stop_proc "$XVFB_PID" 30
  XVFB_PID=""
  { exec 3>&-; } 2>/dev/null || true
  if [[ -n "$WORK_DIR" && -d "$WORK_DIR" ]]; then
    rm -rf "$WORK_DIR" || true
  fi
  if (( exit_code != 0 )); then
    exit "$exit_code"
  fi
}

trap 'cleanup $?' EXIT
trap 'cleanup 130' INT
trap 'cleanup 143' TERM
trap 'cleanup 129' HUP

WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/holm-measure-footprint.XXXXXX")"
RESULTS_TSV="$WORK_DIR/results.tsv"
: > "$RESULTS_TSV"

CLK_TCK="$(getconf CLK_TCK)"
is_uint "$CLK_TCK" && (( CLK_TCK >= 1 )) || die_runtime "unexpected CLK_TCK value: '$CLK_TCK'"

start_xvfb() {
  local run_dir="$1"
  local disp=""
  XVFB_DISP=""

  mkfifo "$run_dir/disp.fifo"
  exec 3<>"$run_dir/disp.fifo"
  Xvfb -displayfd 3 -screen 0 1920x1080x24 -nolisten tcp >"$run_dir/xvfb.log" 2>&1 &
  XVFB_PID=$!

  if read -r -t 2 -u 3 disp; then
    disp="${disp//$'\r'/}"
    disp="${disp//$'\n'/}"
  else
    disp=""
  fi
  { exec 3>&-; } 2>/dev/null || true

  if [[ -n "$disp" && "$disp" =~ ^[0-9]+$ ]] && kill -0 "$XVFB_PID" 2>/dev/null; then
    local ready=0
    local i=0
    while (( i < 30 )); do
      if ! kill -0 "$XVFB_PID" 2>/dev/null; then
        break
      fi
      if xwininfo -display ":$disp" -root >/dev/null 2>&1; then
        ready=1
        break
      fi
      sleep 0.1
      i=$(( i + 1 ))
    done
    if (( ready )); then
      XVFB_DISP="$disp"
      return 0
    fi
  fi

  stop_proc "$XVFB_PID" 30
  XVFB_PID=""

  local d
  for d in $(seq 99 199); do
    if [[ -e "/tmp/.X${d}-lock" || -S "/tmp/.X11-unix/X${d}" ]]; then
      continue
    fi
    Xvfb ":$d" -screen 0 1920x1080x24 -nolisten tcp >"$run_dir/xvfb.log" 2>&1 &
    XVFB_PID=$!
    local i=0
    while (( i < 30 )); do
      if ! kill -0 "$XVFB_PID" 2>/dev/null; then
        break
      fi
      if xwininfo -display ":$d" -root >/dev/null 2>&1; then
        XVFB_DISP="$d"
        return 0
      fi
      sleep 0.1
      i=$(( i + 1 ))
    done
    stop_proc "$XVFB_PID" 30
    XVFB_PID=""
  done

  echo "error: failed to start Xvfb; last log:" >&2
  tail -n 20 "$run_dir/xvfb.log" >&2 || true
  return 1
}

find_viewable_child() {
  local disp="$1"
  local children_out cid
  children_out="$(xwininfo -display ":$disp" -root -children 2>/dev/null)" || return 1
  while IFS= read -r cid; do
    [[ -n "$cid" ]] || continue
    if xwininfo -display ":$disp" -id "$cid" -stats 2>/dev/null | grep -q "Map State: IsViewable"; then
      return 0
    fi
  done < <(awk '
    /^[[:space:]]+[0-9]+ child(ren)?:[[:space:]]*$/ { in_children=1; next }
    in_children && /^[[:space:]]+0x[0-9a-fA-F]+/ {
      match($0, /0x[0-9a-fA-F]+/)
      print substr($0, RSTART, RLENGTH)
    }
  ' <<<"$children_out")
  return 1
}

read_cpu_ticks() {
  local pid="$1"
  awk '{ line=$0; sub(/^.*\) /, "", line); split(line, f, " "); print f[12] + f[13] }' "/proc/$pid/stat"
}

measure_one() {
  local variant_idx="$1"
  local round_tag="$2"
  local label="$3"
  local mode_label="$4"
  local bin_path="$5"
  local run_warmup="$6"
  local run_sample="$7"
  local record_row="$8"

  local run_dir="$WORK_DIR/run_${variant_idx}_${round_tag}"
  mkdir -p "$run_dir/data" "$run_dir/config" "$run_dir/runtime"
  chmod 700 "$run_dir/runtime"

  start_xvfb "$run_dir"
  local disp="$XVFB_DISP"

  local bin_bytes t0_ns deadline_ns now_ns t1_ns start_wall_ms
  bin_bytes="$(stat -c%s "$bin_path")"
  t0_ns="$(date +%s%N)"
  deadline_ns=$(( t0_ns + 15000000000 ))

  env -u WAYLAND_DISPLAY \
    DISPLAY=":$disp" \
    XDG_SESSION_TYPE=x11 \
    HOLM_DATA="$run_dir/data" \
    XDG_CONFIG_HOME="$run_dir/config" \
    XDG_RUNTIME_DIR="$run_dir/runtime" \
    ${EXTRA_ENV[@]+"${EXTRA_ENV[@]}"} \
    "$bin_path" >"$run_dir/app.log" 2>&1 &
  APP_PID=$!

  start_wall_ms=""
  while true; do
    if ! kill -0 "$APP_PID" 2>/dev/null; then
      local rc=0
      wait "$APP_PID" 2>/dev/null || rc=$?
      APP_PID=""
      echo "error: '$label' exited during startup (exit code $rc). Tail of app.log:" >&2
      tail -n 30 "$run_dir/app.log" >&2 || true
      return 1
    fi
    if find_viewable_child "$disp"; then
      t1_ns="$(date +%s%N)"
      start_wall_ms=$(( (t1_ns - t0_ns + 500000) / 1000000 ))
      break
    fi
    now_ns="$(date +%s%N)"
    if (( now_ns >= deadline_ns )); then
      echo "warning: '$label' did not map a viewable X11 window within 15s; recording Start Wall ms as NA" >&2
      start_wall_ms="NA"
      break
    fi
    sleep 0.01
  done

  if (( run_warmup > 0 )); then
    interruptible_sleep "$run_warmup"
  fi
  if ! kill -0 "$APP_PID" 2>/dev/null; then
    local rc=0
    wait "$APP_PID" 2>/dev/null || rc=$?
    APP_PID=""
    echo "error: '$label' exited during warmup (exit code $rc). Tail of app.log:" >&2
    tail -n 30 "$run_dir/app.log" >&2 || true
    return 1
  fi

  local start_ticks start_cpu_ms
  start_ticks="$(read_cpu_ticks "$APP_PID")"
  start_cpu_ms="$(awk -v t="$start_ticks" -v hz="$CLK_TCK" 'BEGIN { printf "%.0f", t * 1000 / hz }')"

  interruptible_sleep "$run_sample"
  if ! kill -0 "$APP_PID" 2>/dev/null; then
    local rc=0
    wait "$APP_PID" 2>/dev/null || rc=$?
    APP_PID=""
    echo "error: '$label' exited during sample period (exit code $rc). Tail of app.log:" >&2
    tail -n 30 "$run_dir/app.log" >&2 || true
    return 1
  fi

  local end_ticks idle_cpu_ms_min
  end_ticks="$(read_cpu_ticks "$APP_PID")"
  idle_cpu_ms_min="$(awk -v s="$start_ticks" -v e="$end_ticks" -v hz="$CLK_TCK" -v sec="$run_sample" 'BEGIN { printf "%.0f", (e - s) * 1000 * 60 / (hz * sec) }')"

  local smaps_file="/proc/$APP_PID/smaps_rollup"
  if [[ ! -r "$smaps_file" ]]; then
    smaps_file="/proc/$APP_PID/smaps"
  fi
  local private_kb pss_kb rss_kb vmpeak_kb threads
  read -r private_kb pss_kb < <(awk '
    /^Private_Clean:/ { pc += $2 }
    /^Private_Dirty:/ { pd += $2 }
    /^Pss:/           { pss += $2 }
    END { printf "%.0f %.0f\n", pc + pd, pss }
  ' "$smaps_file")
  read -r rss_kb vmpeak_kb threads < <(awk '
    /^VmRSS:/   { rss = $2 }
    /^VmPeak:/  { vmp = $2 }
    /^Threads:/ { thr = $2 }
    END { printf "%.0f %.0f %d\n", rss, vmp, thr }
  ' "/proc/$APP_PID/status")

  stop_proc "$APP_PID" 50
  APP_PID=""
  stop_proc "$XVFB_PID" 30
  XVFB_PID=""
  rm -rf "$run_dir"

  if (( record_row )); then
    printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' \
      "$label" "$mode_label" "$round_tag" "$bin_bytes" "$start_wall_ms" "$start_cpu_ms" \
      "$private_kb" "$pss_kb" "$rss_kb" "$vmpeak_kb" "$idle_cpu_ms_min" "$threads" >> "$RESULTS_TSV"
  fi
}

if (( THROWAWAY_WARMUP )); then
  tw_warmup=$(( WARMUP_SEC < 10 ? WARMUP_SEC : 10 ))
  tw_sample=$(( SAMPLE_SEC < 5 ? SAMPLE_SEC : 5 ))
  for idx in "${!VARIANT_BINS[@]}"; do
    measure_one "$idx" "throwaway" "${VARIANT_LABELS[$idx]}" "${VARIANT_MODES[$idx]}" "${VARIANT_BINS[$idx]}" "$tw_warmup" "$tw_sample" 0
  done
fi

for round in $(seq 1 "$ROUNDS"); do
  for idx in "${!VARIANT_BINS[@]}"; do
    measure_one "$idx" "$round" "${VARIANT_LABELS[$idx]}" "${VARIANT_MODES[$idx]}" "${VARIANT_BINS[$idx]}" "$WARMUP_SEC" "$SAMPLE_SEC" 1
  done
done

python3 - "$RESULTS_TSV" "$JSON_PATH" "$MARKDOWN_PATH" "$WARMUP_SEC" "$SAMPLE_SEC" "$ROUNDS" "$THROWAWAY_WARMUP" "$RENDER_MODE" <<'PY'
import json
import os
import sys

tsv_path, json_path, md_path, warmup_s, sample_s, rounds_s, throwaway_s, render_mode = sys.argv[1:9]
warmup_sec = int(warmup_s)
sample_sec = int(sample_s)
rounds_count = int(rounds_s)
throwaway = bool(int(throwaway_s))

rows = []
variant_order = []
with open(tsv_path, "r", encoding="utf-8") as fh:
    for line in fh:
        line = line.rstrip("\n")
        if not line:
            continue
        (
            variant,
            mode_label,
            round_str,
            bin_bytes_s,
            start_wall_s,
            start_cpu_s,
            priv_kb_s,
            pss_kb_s,
            rss_kb_s,
            vmpeak_kb_s,
            idle_cpu_s,
            threads_s,
        ) = line.split("\t")
        if variant not in variant_order:
            variant_order.append(variant)
        rows.append({
            "variant": variant,
            "render_mode": mode_label.lower(),
            "round": int(round_str),
            "binary_mb": round(int(bin_bytes_s) / 1048576.0, 2),
            "start_wall_ms": None if start_wall_s == "NA" else int(start_wall_s),
            "start_cpu_ms": int(start_cpu_s),
            "private_mb": round(int(priv_kb_s) / 1024.0, 1),
            "pss_mb": round(int(pss_kb_s) / 1024.0, 1),
            "rss_mb": round(int(rss_kb_s) / 1024.0, 1),
            "vmpeak_mb": round(int(vmpeak_kb_s) / 1024.0, 1),
            "idle_cpu_ms_min": int(idle_cpu_s),
            "threads": int(threads_s),
        })

def fmt_cell(val, decimals=None):
    if val is None:
        return "NA"
    if decimals is None:
        return str(val)
    return f"{val:.{decimals}f}"

round_headers = [
    "Variant", "Mode", "Round", "Binary MB", "Start Wall ms", "Start CPU ms",
    "Private MB", "PSS MB", "RSS MB", "VmPeak MB", "Idle CPU ms/min", "Threads"
]
round_table_rows = [
    [
        r["variant"],
        r["render_mode"].upper(),
        str(r["round"]),
        fmt_cell(r["binary_mb"], 2),
        fmt_cell(r["start_wall_ms"]),
        fmt_cell(r["start_cpu_ms"]),
        fmt_cell(r["private_mb"], 1),
        fmt_cell(r["pss_mb"], 1),
        fmt_cell(r["rss_mb"], 1),
        fmt_cell(r["vmpeak_mb"], 1),
        fmt_cell(r["idle_cpu_ms_min"]),
        fmt_cell(r["threads"]),
    ]
    for r in rows
]

averages = []
for variant in variant_order:
    group = [r for r in rows if r["variant"] == variant]
    wall_vals = [r["start_wall_ms"] for r in group if r["start_wall_ms"] is not None]
    avg_wall = round(sum(wall_vals) / len(wall_vals), 1) if wall_vals else None
    averages.append({
        "variant": variant,
        "render_mode": group[0]["render_mode"],
        "binary_mb": round(sum(r["binary_mb"] for r in group) / len(group), 2),
        "start_wall_ms": avg_wall,
        "start_cpu_ms": round(sum(r["start_cpu_ms"] for r in group) / len(group), 1),
        "private_mb": round(sum(r["private_mb"] for r in group) / len(group), 1),
        "pss_mb": round(sum(r["pss_mb"] for r in group) / len(group), 1),
        "rss_mb": round(sum(r["rss_mb"] for r in group) / len(group), 1),
        "vmpeak_mb": round(sum(r["vmpeak_mb"] for r in group) / len(group), 1),
        "idle_cpu_ms_min": round(sum(r["idle_cpu_ms_min"] for r in group) / len(group), 1),
        "threads": round(sum(r["threads"] for r in group) / len(group), 1),
    })

avg_headers = [
    "Variant", "Mode", "Binary MB", "Start Wall ms", "Start CPU ms",
    "Private MB", "PSS MB", "RSS MB", "VmPeak MB", "Idle CPU ms/min", "Threads"
]
avg_table_rows = [
    [
        a["variant"],
        a["render_mode"].upper(),
        fmt_cell(a["binary_mb"], 2),
        fmt_cell(a["start_wall_ms"], 1),
        fmt_cell(a["start_cpu_ms"], 1),
        fmt_cell(a["private_mb"], 1),
        fmt_cell(a["pss_mb"], 1),
        fmt_cell(a["rss_mb"], 1),
        fmt_cell(a["vmpeak_mb"], 1),
        fmt_cell(a["idle_cpu_ms_min"], 1),
        fmt_cell(a["threads"], 1),
    ]
    for a in averages
]

def print_ascii_table(headers, table_rows):
    widths = [len(h) for h in headers]
    for row in table_rows:
        for i, cell in enumerate(row):
            if len(cell) > widths[i]:
                widths[i] = len(cell)
    def fmt_line(cells):
        parts = []
        for i, cell in enumerate(cells):
            if i in (0, 1):
                parts.append(cell.ljust(widths[i]))
            else:
                parts.append(cell.rjust(widths[i]))
        return " | ".join(parts)
    print(fmt_line(headers))
    print("-+-".join("-" * w for w in widths))
    for row in table_rows:
        print(fmt_line(row))

mode_desc = {
    "cpu": "CPU (HOLM_CPU=1)",
    "gpu": "GPU (HOLM_GPU=1)",
}.get(render_mode, "Auto (GPU with CPU fallback)")
print(f"Render mode: {mode_desc}")
print_ascii_table(round_headers, round_table_rows)
print()
print("AVERAGES")
print_ascii_table(avg_headers, avg_table_rows)

if json_path:
    parent = os.path.dirname(os.path.abspath(json_path))
    if parent:
        os.makedirs(parent, exist_ok=True)
    payload = {
        "render_mode": render_mode,
        "render_mode_label": mode_desc,
        "warmup_seconds": warmup_sec,
        "sample_seconds": sample_sec,
        "rounds": rounds_count,
        "throwaway_warmup": throwaway,
        "results": rows,
        "averages": averages,
    }
    with open(json_path, "w", encoding="utf-8") as fh:
        json.dump(payload, fh, indent=2)
        fh.write("\n")

if md_path:
    parent = os.path.dirname(os.path.abspath(md_path))
    if parent:
        os.makedirs(parent, exist_ok=True)
    md_lines = [
        f"Render mode: {mode_desc}",
        "",
        "| " + " | ".join(avg_headers) + " |",
        "|---" + "|---" * (len(avg_headers) - 1) + "|",
    ]
    for row in avg_table_rows:
        md_lines.append("| " + " | ".join(row) + " |")
    with open(md_path, "w", encoding="utf-8") as fh:
        fh.write("\n".join(md_lines) + "\n")
PY
