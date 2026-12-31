# build-setup Specification

## Purpose

Gives a project's Gradle or Maven build the tools that the chosen hooks call, without changing how the build behaves for anyone else.

## Requirements

### Requirement: Missing tools are added with the hook
When a selected hook needs a tool that was not found in the project's build, the CLI SHALL add the tool in the same operation that configures the hook.

#### Scenario: Gradle project without Spotless
- **WHEN** the user confirms `format-gradle` in a project whose build has no Spotless
- **THEN** the build gains Spotless and the hook runs without any manual step

#### Scenario: Kotlin build file
- **WHEN** the project uses `build.gradle.kts`
- **THEN** the result is the same as with `build.gradle`

#### Scenario: Hook that needs no change
- **WHEN** a hook can call its tool without any change to the project
- **THEN** no build file changes

### Requirement: Existing tools are respected
The CLI SHALL NOT add or reconfigure a tool that the project's build files already declare, in the project's folder or in its modules.

#### Scenario: Project with its own formatter
- **WHEN** the build already configures Spotless with another code style
- **THEN** no build file changes and the hook formats with that style

#### Scenario: Tool only in a comment
- **WHEN** the build mentions the tool only in a comment
- **THEN** the tool counts as not found

### Requirement: The normal build does not change
Tools added by the CLI SHALL run only when a hook calls them.

#### Scenario: Build outside the hooks
- **WHEN** the code breaks a rule of an added linter and someone runs the project's usual build
- **THEN** the build gives the same result as before the setup

#### Scenario: Tests hook
- **WHEN** an added linter would reject the code and only the tests hook runs
- **THEN** the linter does not affect the result

#### Scenario: Maven profile active by default
- **WHEN** the tests depend on a profile that is active by default
- **THEN** the profile stays active in the tests hook

### Requirement: Added hooks really check
A hook whose tool was added by the CLI SHALL fail when the code breaks what it checks, in projects with one or several modules.

#### Scenario: Problem in a module
- **WHEN** a module has code that breaks a rule of an added tool
- **THEN** its hook fails and names the file

### Requirement: Project repositories are used
Added tools SHALL be downloaded from the repositories the project or machine already uses, and the CLI SHALL NOT write a repository address.

#### Scenario: Internal registry
- **WHEN** the project declares an internal repository for its plugins
- **THEN** the added tools come from it

### Requirement: Formatting covers only the changed files
The recommended formatting hooks for Gradle and Maven SHALL fix only the files handed to the hook.

#### Scenario: Legacy code
- **WHEN** a commit changes one file in a project with many badly formatted files
- **THEN** only that file is formatted and the others do not fail the hook

#### Scenario: Special characters in a name
- **WHEN** a changed file has characters with a special meaning in patterns
- **THEN** that file, and no other, is formatted

### Requirement: Build edits are safe
The CLI SHALL change only the text it adds to a build file. When it cannot guarantee that, it SHALL leave the file alone, leave the hook out of the configuration, and show the text to add by hand.

#### Scenario: Comments and formatting
- **WHEN** a tool is added to a file with comments and unusual spacing
- **THEN** everything outside the addition stays identical, line endings included

#### Scenario: File that cannot be edited
- **WHEN** the structure of the build file is not one the CLI supports
- **THEN** the file stays as it was and the message names it, the hook and the text to add

#### Scenario: Text added by hand
- **WHEN** the user adds the shown text and selects the hook again
- **THEN** the CLI recognizes it and configures the hook

### Requirement: Additions follow the selection
When a hook is removed, or the configuration moves to another release, the CLI SHALL remove or update what it had added for it. Additions that someone changed SHALL be kept and reported.

#### Scenario: Last hook removed
- **WHEN** the user removes the only hook that needed an addition
- **THEN** the build files return to what they were before it

#### Scenario: Other hooks remain
- **WHEN** one of two hooks with additions is removed
- **THEN** only its own part disappears

#### Scenario: Newer release
- **WHEN** the new release brings another version of an added tool
- **THEN** the review shows the change to the build with the rest of the update

#### Scenario: Addition changed by the user
- **WHEN** someone edited the added text and its hook is removed
- **THEN** the text stays and the CLI says where it is
