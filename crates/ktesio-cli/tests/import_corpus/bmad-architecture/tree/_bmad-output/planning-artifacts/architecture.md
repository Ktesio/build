# Toolshed Architecture

## Runtime

One program serves the desk and the phone.
It runs on the shed's own machine.

## Storage

Everything is in one SQLite file.
A copy is made each night.

## Mail

Mail leaves through one queue.
A failed mail is tried three times.
