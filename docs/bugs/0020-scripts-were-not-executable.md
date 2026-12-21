# 0020: Scripts were not executable in a fresh clone

**Found while:** running the local pipeline on a new Linux machine

## Symptom

Every Rust test passed, then `scripts/ci.sh` stopped with `scripts/check-config.sh: Permission denied`.

## Root cause

The scripts were committed from Windows with mode 100644. The first machine kept its working copy on a Windows drive, where WSL reports every file as executable, so the missing bit never showed.

## Fix

Every script that is meant to be run is now committed with mode 100755.

## Regression check

`scripts/ci.sh` calls `scripts/check-config.sh` directly, so on a Linux filesystem it fails if that script loses its executable bit.
