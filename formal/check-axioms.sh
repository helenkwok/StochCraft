#!/usr/bin/env bash
# Prints the axioms each theorem in Formal/ depends on, and fails if any is not one of Lean's
# three standard axioms (propext, Classical.choice, Quot.sound). `lake build --wfail` already
# fails on a `sorry`, but a declared `axiom` builds without a warning, and so would every theorem
# that uses it. Run after `lake build`, from any folder.
set -euo pipefail
cd "$(dirname "$0")"

check=$(mktemp --suffix=.lean)
trap 'rm -f "$check"' EXIT
{
  echo "import Formal"
  sed -n "s/^\(theorem\|lemma\) \([[:alnum:]_.']*\).*/#print axioms Formal.\2/p" Formal/*.lean
} > "$check"
expected=$(grep -c '^#print axioms' "$check" || true)
if [ "$expected" -eq 0 ]; then
  echo "no theorems found in Formal/" >&2
  exit 1
fi

out=$(lake env lean "$check")
printf '%s\n' "$out"

# A long list can wrap onto several lines, so read the output as one line.
flat=$(printf '%s' "$out" | tr '\n' ' ')
reported=$(printf '%s' "$flat" | grep -o "depends on axioms: \[[^]]*\]\|does not depend on any axioms" | wc -l)
if [ "$reported" -ne "$expected" ]; then
  echo "expected an axiom report for each of $expected theorems, found $reported" >&2
  exit 1
fi
others=$(printf '%s' "$flat" | grep -o "depends on axioms: \[[^]]*\]" \
  | sed 's/^depends on axioms: \[//; s/\]$//' | tr ',' '\n' | tr -d ' ' \
  | grep -v -x -e propext -e Classical.choice -e Quot.sound -e '' | sort -u || true)
if [ -n "$others" ]; then
  echo "theorems depend on axioms beyond Lean's standard three:" >&2
  printf '  %s\n' $others >&2
  exit 1
fi
echo "all $expected theorems use only Lean's standard axioms"
