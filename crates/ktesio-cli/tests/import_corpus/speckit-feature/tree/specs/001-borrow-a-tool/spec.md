# Feature Specification: Borrow a tool

**Feature Branch**: `001-borrow-a-tool`
**Status**: Draft

## User Scenarios & Testing

### User Story 1 - Reserve a drill (Priority: P1)

A member reserves a drill for the weekend.

**Acceptance Scenarios**:

1. **Given** a free drill, **When** a member reserves it, **Then** it is held for two days.
2. **Given** a held drill, **When** another member asks, **Then** the next free day is shown.

### User Story 2 - Return it (Priority: P2)

A member brings the drill back.

**Acceptance Scenarios**:

1. **Given** a lent drill, **When** it is scanned in, **Then** it is free again.

## Requirements

### Functional Requirements

- **FR-001**: The system MUST hold a reserved tool for two days.
- **FR-002**: The system MUST show the next free day of a held tool.
- **FR-003**: The system MUST charge for late returns [NEEDS CLARIFICATION: how much a day?]

## Clarifications

### Session 2026-03-02

- Q: Who may reserve? → A: Members only
- Q: How long is a tool held? → A: Two days
