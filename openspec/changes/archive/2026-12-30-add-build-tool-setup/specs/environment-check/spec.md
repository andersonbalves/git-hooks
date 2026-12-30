# Spec Delta

## ADDED Requirements

### Requirement: Build tool check
The CLI SHALL warn when a configured hook depends on an addition to the build that is no longer there, naming the hook, the file and how to restore it.

#### Scenario: Addition deleted
- **WHEN** someone deleted what `format-gradle` had added to the build
- **THEN** `doctor` names the hook and the file, and exits with code 1

#### Scenario: Addition damaged
- **WHEN** an addition lost its tool and the comments that delimit it are damaged
- **THEN** `doctor` names the hook, the file and what to repair, and exits with code 1

#### Scenario: Tool configured by the project
- **WHEN** the hook uses a tool that the project itself declares
- **THEN** `doctor` does not report it
