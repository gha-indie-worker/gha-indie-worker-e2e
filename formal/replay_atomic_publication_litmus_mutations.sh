#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C
model=$(dirname -- "$0")/atomic_publication_litmus.smt2
test "$(git hash-object "$model")" = b22014090f3e0f35bdeb59976a0b125399b351a0
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
names=(release_acquire_forbids_stale release_acquire_payload_exact published_read_success_feasible relaxed_publish_stale_witness relaxed_observe_stale_witness initial_flag_read_stale_witness writer_order_removed_mutation reader_order_removed_mutation coherence_removed_mutation)
replay() {
  local path=$1 pattern=$2 i
  test "${#pattern}" = "${#names[@]}"
  timeout 60s z3 -smt2 "$path" > "$work/out" 2> "$work/err"
  test ! -s "$work/err"
  for i in "${!names[@]}"; do
    printf '%s\n' "${names[i]}"
    case ${pattern:i:1} in U) echo unsat;; S) echo sat;; *) return 1;; esac
  done > "$work/expected"
  diff -u "$work/expected" "$work/out"
}
mutate() {
  local label=$1 old=$2 new=$3 pattern=$4
  awk -v old="$old" -v new="$new" '
    index($0,old) {
      p=index($0,old); tail=substr($0,p+length(old));
      if(index(tail,old)) exit 3;
      $0=substr($0,1,p-1) new tail; count++
    }
    { print }
    END { if(count!=1) exit 4 }
  ' "$model" > "$work/mutant.smt2"
  ! cmp -s "$model" "$work/mutant.smt2"
  replay "$work/mutant.smt2" "$pattern"
  printf 'PUBLICATION_MUTATION_DETECTED %s\n' "$label"
}
replay "$model" UUSSSSSSS
cat "$work/out"
mutate no_synchronizes_with '(define-fun sw () Bool (and read_published release acquire))' '(define-fun sw () Bool false)' SSSSSSSSS
mutate no_happens_before '(define-fun hb () Bool (and writer_order sw reader_order))' '(define-fun hb () Bool false)' SSSSSSSSS
mutate no_coherence '(define-fun coherence () Bool (=> hb (not stale)))' '(define-fun coherence () Bool true)' SSSSSSSSS
mutate unconstrained_payload '(define-fun read_relation () Bool (= result (ite stale init payload)))' '(define-fun read_relation () Bool true)' USSSSSSSS
printf '%s\n' 'PUBLICATION_LITMUS_MUTATIONS_PASS 2 UNSAT 7 SAT 4 MUTATIONS'
