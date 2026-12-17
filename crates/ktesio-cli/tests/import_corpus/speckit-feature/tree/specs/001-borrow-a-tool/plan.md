# Implementation Plan: Borrow a tool

## Storage

Reservations live in one table.
One row per tool and day.

## Clock

Days are counted in the shed's own time zone.
Nothing reads the visitor's clock.

## Reminders

A reminder goes out the day before a tool is due.
It goes by mail only.
