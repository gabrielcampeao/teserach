# 0016: WSL stopped the cluster when no session was open

**Found while:** installing the platform on a Windows host

## Symptom

The whole virtual machine stopped several times during the day, taking the cluster, the registry and one image build with it.

## Root cause

The first diagnosis was memory pressure, and it was wrong. The journal shows no out of memory event in any of the four boots inspected. Each one ends with `InitTerminateInstance` and `systemctl poweroff`. WSL stops an instance once no `wsl.exe` session is attached, and running containers do not count as activity.

## Fix

Keep one session open while the cluster is in use, for example with `wsl.exe -d Ubuntu -- sleep infinity`.

## Regression check

None is automated, because the behaviour belongs to the host. `journalctl --list-boots` shows whether it happened again.

## Lesson

Read the journal of the previous boot before blaming resources.
