# Leftlit

Leftlit shows which dev servers are running on each of the user's machines, starts and stops the ones the user defined, and cleans up the ones left behind.

## Machines

**Host**:
A machine whose servers Leftlit watches and controls, such as the user's laptop or a headless box reached over SSH.
_Avoid_: machine, node, remote

**Agent**:
The Leftlit program that stays running on a **Host**, watches its **Listeners**, and owns the processes of its **Presets**.
_Avoid_: daemon, supervisor, helper

**Tunnel**:
An SSH connection the app holds so that one port of a **Host** opens on this Mac's `localhost`.
_Avoid_: proxy, forward, link

## Servers

**Listener**:
A process on a **Host** that is listening on one or more TCP ports, whoever started it.
_Avoid_: port, socket

**Preset**:
A server the user defined in advance on a **Host** (command, working folder, expected ports) so Leftlit can start and stop it with one click.
_Avoid_: profile, template, script

**Leftover**:
A **Listener** the user started that belongs to no running **Preset** and is not a **Coding agent**, such as a Vite server pushed to port 5174 and forgotten.
_Avoid_: stray, zombie, orphan

**Coding agent**:
A program the user gives work to, such as Claude Code or Codex, that opens a port of its own while it runs. It is never a **Leftover**; the servers it starts for the user are.
_Avoid_: agent session, AI session

**Duplicate group**:
Two or more **Leftovers** on the same **Host** started from the same working folder by the same command, whatever port each was given; usually one server started several times. Different servers of one folder, such as a web server and its API, are not duplicates.
_Avoid_: cluster, clone

## Actions

**Stop**:
Asking a process to exit, then forcing it if it has not exited in time.
_Avoid_: kill, terminate

**Sweep**:
**Stopping** several **Leftovers** in one confirmed action.
_Avoid_: cleanup, purge, reap
