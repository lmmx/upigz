#!/bin/sh
set -eu
cd "$(git rev-parse --show-toplevel)/lean"
audit=../research/w35_audit
lake build Upigz.EndToEnd Upigz.BoundaryDiscovery Upigz.ParallelSchedule \
    Upigz.MultiMemberPlan Upigz.CheckpointEncoder Upigz.RingReplay
lake env lean -DwarningAsError=true "$audit/Frontier.lean"
