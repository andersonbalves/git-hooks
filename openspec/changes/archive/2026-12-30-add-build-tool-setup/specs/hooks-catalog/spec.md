# Spec Delta

## ADDED Requirements

### Requirement: Build additions
Maintainers SHALL be able to declare, for a hook, how to recognize its tool in a build, what to add when it is not there, and the arguments that only apply in one of the cases. The generated file SHALL include them.

#### Scenario: Consumer tool reads an addition
- **WHEN** a hook declares an addition for Gradle
- **THEN** the generated file has everything needed to apply it, and the consumer tool has no rule about that hook

#### Scenario: Incomplete declaration
- **WHEN** an addition has no way to recognize its tool, or names an unknown build tool
- **THEN** the catalog verification fails and names the hook

### Requirement: Format version protects older tools
The format version SHALL change when an older consumer tool would configure hooks incorrectly with the new file.

#### Scenario: Older consumer tool
- **WHEN** a consumer tool that does not know build additions reads a release that has them
- **THEN** it refuses the file and asks for its own update

#### Scenario: Earlier release
- **WHEN** a current consumer tool reads a release from before build additions
- **THEN** it works as it did with that release
