# hooks-catalog Specification

## Purpose

Publishes, with each catalog release, one description of every available hook and of the recommendations, so consumer tools need no other file and carry no rules about specific hooks.

## Requirements

### Requirement: Complete generated catalog
The build SHALL generate one machine-readable file with every exported hook: id, category, description, language, stages, entry, arguments and pinned dependencies. The file SHALL also hold the profiles and declare its format version.

#### Scenario: Hook that no profile recommends
- **WHEN** the catalog exports a hook that no profile mentions
- **THEN** the generated file describes it like any other

#### Scenario: New hook from a mirror
- **WHEN** a mirror update brings a new hook and the outputs are built
- **THEN** the hook appears without any hand-written entry

#### Scenario: Outdated file
- **WHEN** the generated file differs from what the sources produce
- **THEN** the catalog verification fails

### Requirement: Hand-written facts
Maintainers SHALL be able to add to any exported hook, recommended or not, a short description, its approved stages, and the file patterns that decide its preselection: ones that must exist and ones that must not.

#### Scenario: Short description
- **WHEN** a hook has a hand-written short description
- **THEN** the generated file uses it instead of the upstream text

#### Scenario: Hook without any description
- **WHEN** a hook has neither a hand-written nor an upstream description
- **THEN** the catalog verification fails and names the hook

#### Scenario: Unknown hook
- **WHEN** a fact or a profile names a hook the catalog does not export
- **THEN** the catalog verification fails and names it

### Requirement: Approved stages are safe
A stage SHALL be approved for a hook only when the hook does its job there. The recommended stage MUST be among the approved ones.

#### Scenario: Recommendation outside the approved stages
- **WHEN** a profile recommends a hook in a stage that is not approved for it
- **THEN** the catalog verification fails and names the hook

### Requirement: Files that make a category relevant
A category SHALL be able to declare the file patterns that make its hooks relevant to a project.

#### Scenario: Unknown category
- **WHEN** patterns are declared for a category that does not exist
- **THEN** the catalog verification fails and names the category

### Requirement: Coverage arguments
Each profile that has a minimum coverage SHALL say which argument of which hook carries it, or which project file holds it.

#### Scenario: Argument that no longer matches
- **WHEN** a coverage argument matches nothing in the recommended entry
- **THEN** the catalog verification fails and names the profile and the hook

### Requirement: Questions by level
Each profile SHALL group its open questions by the level that raises them.

#### Scenario: Default level
- **WHEN** a consumer tool sets up the `default` level
- **THEN** it can leave out the questions that only matter in `strict`

### Requirement: Minimum prek version
The catalog SHALL declare the oldest `prek` version its recommendations support.

#### Scenario: Missing version
- **WHEN** the version is absent or malformed
- **THEN** the catalog verification fails

### Requirement: Hand-edited and generated files are kept apart
Hand-edited catalog settings SHALL live in `config/` and generated data in `config/generated/`. The only generated files elsewhere SHALL be the root hooks manifest and the Markdown documents.

#### Scenario: Building the outputs
- **WHEN** a maintainer runs the build
- **THEN** it writes only to `config/generated/`, `.pre-commit-hooks.yaml`, `docs/HOOKS.md`, `THIRD_PARTY_NOTICES.md` and the mirrors' `README.md` files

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
