#!/usr/bin/env bash
set -euo pipefail
model=${1:?expected model path}
test "$(git hash-object "$model")" = b954370920a6576d27764148a4904c276ac01939
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
source_text=$(cat "$model")
names=(overflow_equivalence success_exact overflow_no_publication retry_no_publication retry_rank zero_budget_no_retry overflow_wrap_mutant stale_compare_mutant aba_success_cover negative_overflow_cover)
replay() {
  local path=$1 pattern=$2 i
  test "${#pattern}" = "${#names[@]}"
  timeout 90s z3 -smt2 "$path" > "$work/out" 2> "$work/err"
  test ! -s "$work/err"
  for i in "${!names[@]}"; do
    printf '%s\n' "${names[i]}"
    case ${pattern:i:1} in U) echo unsat;; S) echo sat;; *) return 1;; esac
  done > "$work/expected"
  diff -u "$work/expected" "$work/out"
}
mutate() {
  local name=$1 old=$2 new=$3 pattern=$4 suffix
  [[ "$source_text" == *"$old"* ]]
  suffix=${source_text#*"$old"}
  [[ "$suffix" != *"$old"* ]]
  printf '%s\n' "${source_text/"$old"/"$new"}" > "$work/$name.smt2"
  ! cmp -s "$model" "$work/$name.smt2"
  replay "$work/$name.smt2" "$pattern"
  echo "CAS_I64_MUTANT_DETECTED $name"
}
replay "$model" UUUUUUSSSS
overflow='(define-fun overflow () Bool (and (= ((_ extract 63 63) observed) ((_ extract 63 63) delta)) (distinct ((_ extract 63 63) observed) ((_ extract 63 63) sum))))'
mutate wrap_overflow "$overflow" '(define-fun overflow () Bool false)' SSUUUUUSSU
mutate publish_on_retry '(ite success sum current)' '(ite (or success retry) sum current)' UUUSUUSSSS
mutate no_rank_decrease '(bvsub remaining writes)' 'remaining' UUUUSUSSSS
mutate ignore_compare '(define-fun success () Bool (and (not overflow) (= current observed)))' '(define-fun success () Bool (not overflow))' UUUSUUSSSS
mutate unsigned_overflow "$overflow" '(define-fun overflow () Bool (bvult sum observed))' SSUUUUSSSS
echo CAS_I64_MUTATIONS_PASS_5
