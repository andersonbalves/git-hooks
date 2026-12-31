import {existsSync, rmSync} from 'node:fs';
import {join} from 'node:path';
import {describe, expect, test} from 'vitest';
import {planChanges, selectedOf, type Setup} from '../src/app/setup.ts';
import {compose} from '../src/domain/build.ts';
import {keyOf, parseCatalog} from '../src/domain/catalog.ts';
import {CATALOG, CATALOG_TEXT, catalogRepository, changedCatalog, cli, git, hooksIn, readIn, release, repository, REV, setupOf, tempDir, writeTree} from './support.ts';

const SCRIPT = 'gradle/git-hooks.gradle';
const NEXT = 'v2027.01.02.1';
const POM = `<?xml version="1.0"?>
<!-- <profiles> in a comment -->
<project xmlns="http://maven.apache.org/POM/4.0.0">
    <modelVersion>4.0.0</modelVersion>
    <description><![CDATA[ </project> ]]></description>
    <artifactId>x</artifactId>   <!-- odd   spacing -->
</project>
`;
const WITH_PROFILES = POM.replace('</project>\n', '    <profiles>\n        <profile>\n            <id>dev</id>\n        </profile>\n    </profiles>\n</project>\n');
const selected = (setup: Setup) => selectedOf(setup.projects[0]).map(({hook}) => keyOf(hook));
const reasons = (setup: Setup) => Object.fromEntries(setup.projects[0].choices.map(({hook, reason}) => [keyOf(hook), reason]));
const argsOf = (setup: Setup, key: string) => setup.projects[0].choices.find(({hook}) => keyOf(hook) === key)?.hook.args;

describe('finding tools', () => {
  test.each([
    ['a plugin id', {'build.gradle': "plugins { id 'com.diffplug.spotless' version '8' }"}, true],
    ['a Kotlin build', {'build.gradle.kts': 'plugins { id("com.diffplug.spotless") }'}, true],
    ['a module', {'build.gradle': '', 'app/build.gradle': "apply plugin: 'com.diffplug.spotless'"}, true],
    ['a version catalog', {'build.gradle': '', 'gradle/libs.versions.toml': 'spotless = { id = "com.diffplug.spotless", version = "8" }'}, true],
    ['buildSrc', {'build.gradle': '', 'buildSrc/build.gradle': "implementation 'com.diffplug.spotless:spotless-plugin-gradle:8'"}, true],
    ['after an address', {'build.gradle': "maven { url 'https://x.y' }; id 'com.diffplug.spotless'"}, true],
    ['a line comment', {'build.gradle': "// id 'com.diffplug.spotless'"}, false],
    ['a block comment', {'build.gradle': "/*\n id 'com.diffplug.spotless'\n*/"}, false],
    ['a comment in a version catalog', {'build.gradle': '', 'gradle/libs.versions.toml': '# "com.diffplug.spotless"'}, false],
    ['a longer name', {'build.gradle': "id 'com.diffplug.spotless-other'"}, false],
  ])('%s', async (_, files, found) => {
    const setup = await setupOf(repository(files as Record<string, string>), catalogRepository());
    expect(selected(setup)).toContain('format-gradle');
    expect(planChanges(setup).some(({path}) => path === SCRIPT)).toBe(!found);
  });

  test('linters are preselected only when the build has them', async () => {
    const without = await setupOf(repository({'build.gradle': ''}), catalogRepository());
    expect(selected(without)).not.toContain('lint-pmd-gradle');
    expect(reasons(without)['lint-pmd-gradle']).toBe('adds PMD to the build');
    const having = await setupOf(repository({'build.gradle': "plugins { id 'pmd' }"}), catalogRepository());
    expect(selected(having)).toContain('lint-pmd-gradle');
    const maven = await setupOf(repository({'pom.xml': POM}), catalogRepository());
    expect(reasons(maven)['lint-pmd-maven']).toBe('PMD is not in the build');
  });

  test('Maven tests bring JaCoCo only where the project has none', async () => {
    const strict = async (pom: string) => {
      const address = catalogRepository();
      const root = repository({'pom.xml': pom});
      expect((await cli(root, address, 'init', '--level', 'strict', '--yes')).code).toBe(0);
      return setupOf(root, address);
    };
    expect(argsOf(await strict(POM), 'tests-maven')?.filter(arg => arg.startsWith('org.jacoco'))).toHaveLength(2);
    const own = await strict(POM.replace('<artifactId>x', '<x>jacoco-maven-plugin</x><artifactId>x'));
    expect(argsOf(own, 'tests-maven')?.at(-1)).toBe('verify');
    expect(own.projects[0].level).toBe('strict');
    expect(planChanges(own)).toEqual([]);
  });
});

describe('a Gradle build', () => {
  test.each([
    ['build.gradle', "plugins { id 'java' }\n", "apply from: 'gradle/git-hooks.gradle'"],
    ['build.gradle.kts', 'plugins { java }\r\n', 'apply(from = "gradle/git-hooks.gradle")'],
    ['build.gradle', "plugins { id 'java' } // no line break", "apply from: 'gradle/git-hooks.gradle'"],
  ])('%s gains one line and a file, and loses both with the last hook', async (path, text, line) => {
    const address = catalogRepository();
    const root = repository({[path]: text});
    expect((await cli(root, address, 'init', '--level', 'light', '--yes')).code).toBe(0);
    expect(readIn(root, path).startsWith(text.trimEnd())).toBe(true);
    expect(readIn(root, path)).toContain(line);
    expect(readIn(root, SCRIPT)).toContain('SpotlessPlugin');
    expect(readIn(root, SCRIPT)).not.toMatch(/pmd|jacoco|\/\/@/);
    expect(await cli(root, address, 'add', 'typos', '--dry-run')).toMatchObject({code: 0, out: expect.not.stringContaining(SCRIPT)});

    expect((await cli(root, address, 'add', 'lint-pmd-gradle', '--yes')).code).toBe(0);
    expect(readIn(root, SCRIPT)).toMatch(/SpotlessPlugin[\s\S]*'pmd'/);
    expect(readIn(root, path).split('git-hooks.gradle')).toHaveLength(2);
    expect((await cli(root, address, 'remove', 'format-gradle', '--yes')).code).toBe(0);
    expect(readIn(root, SCRIPT)).not.toContain('SpotlessPlugin');

    const last = await cli(root, address, 'remove', 'lint-pmd-gradle', '--yes');
    expect(last.out).toContain(`removed ${SCRIPT}`);
    expect(existsSync(join(root, SCRIPT))).toBe(false);
    expect(readIn(root, path)).toBe(text);
  });

  test('a project with settings only gets a build file, which goes away again', async () => {
    const address = catalogRepository();
    const root = repository({'settings.gradle.kts': ''});
    await cli(root, address, 'init', '--level', 'light', '--yes');
    expect(readIn(root, 'build.gradle.kts')).toContain('apply(from');
    await cli(root, address, 'remove', 'format-gradle', '--yes');
    expect(existsSync(join(root, 'build.gradle.kts'))).toBe(false);
  });

  test('a project in a folder keeps everything in it', async () => {
    const root = repository({'svc/build.gradle': ''});
    await cli(root, catalogRepository(), 'init', '--level', 'light', '--yes');
    expect(readIn(root, `svc/${SCRIPT}`)).toContain('Spotless');
    expect(existsSync(join(root, SCRIPT))).toBe(false);
  });

  test('what somebody changed stays, and a hook it cannot serve is left out', async () => {
    const address = catalogRepository();
    const root = repository({'build.gradle': ''});
    await cli(root, address, 'init', '--level', 'light', '--yes');
    const mine = readIn(root, SCRIPT).replace('googleJavaFormat()', 'palantirJavaFormat()');
    writeTree(root, {[SCRIPT]: mine});
    const added = await cli(root, address, 'add', 'lint-pmd-gradle', 'typos', '--yes');
    expect(added.out).toContain('lint-pmd-gradle was left out');
    expect(hooksIn(root, 'prek.toml')).toContain('typos');
    expect(hooksIn(root, 'prek.toml')).not.toContain('lint-pmd-gradle');
    const removed = await cli(root, address, 'remove', 'format-gradle', '--yes');
    expect(removed.out).toContain(`${SCRIPT} keeps what somebody changed`);
    expect(readIn(root, SCRIPT)).toBe(mine);
  });
});

describe('a POM', () => {
  test.each([
    ['without profiles', POM],
    ['with profiles', WITH_PROFILES],
    ['with Windows line endings', WITH_PROFILES.replaceAll('\n', '\r\n')],
    ['without a final line break', POM.trimEnd()],
  ])('%s gains a profile and returns to what it was', async (_, pom) => {
    const address = catalogRepository();
    const root = repository({'pom.xml': pom});
    expect((await cli(root, address, 'init', '--level', 'light', '--yes')).code).toBe(0);
    const after = readIn(root, 'pom.xml');
    expect(after).toMatch(/<profile>\s*<id>git-hooks<\/id>/);
    expect(after.match(/<profiles>/g)).toHaveLength(2); // one is in the comment
    expect(after.match(/<!-- git-hooks/g)).toHaveLength(2);
    if (pom.includes('\r\n')) expect(after.replaceAll('\r\n', '')).not.toContain('\n');
    expect(planChanges(await setupOf(root, address))).toEqual([]);
    expect((await cli(root, address, 'remove', 'format-maven', '--yes')).code).toBe(0);
    expect(readIn(root, 'pom.xml')).toBe(pom);
  });

  test.each([
    ['a profile of the same name', WITH_PROFILES.replace('dev', 'git-hooks'), 'a `git-hooks` profile of its own'],
    ['a namespace prefix', '<m:project>\n</m:project>\n', 'not one git-hooks can edit'],
    ['tags that do not match', '<project>\n<a>\n</project>\n', 'not one git-hooks can edit'],
    ['an empty list of profiles', '<project>\n<profiles/>\n</project>\n', 'not one git-hooks can edit'],
    ['a single line', '<project><a/></project>', 'shares its line'],
    ['damaged marks', POM.replace('</project>\n', '<!-- git-hooks: begin -->\n</project>\n'), 'are damaged'],
  ])('with %s is left alone, with the text to paste', async (_, pom, why) => {
    const root = repository({'pom.xml': pom});
    const {code, out} = await cli(root, catalogRepository(), 'init', '--level', 'light', '--yes');
    expect(code).toBe(0);
    expect(out).toContain('format-maven was left out');
    expect(out).toContain('inside `<profiles>` in pom.xml');
    expect(out).not.toContain('Spotless for format-maven');
    expect(out).not.toMatch(/is missing:.*format-maven/);
    expect(out).toContain(why);
    expect(out).toContain('<artifactId>spotless-maven-plugin</artifactId>');
    expect(readIn(root, 'pom.xml')).toBe(pom);
    expect(hooksIn(root, 'prek.toml')).not.toContain('format-maven');
  });

  test('text pasted by hand is recognized', async () => {
    const address = catalogRepository();
    const pasted = `<!-- git-hooks: begin -->\n${compose(CATALOG.builds.maven ?? '', ['spotless'])}<!-- git-hooks: end -->\n`;
    const root = repository({'pom.xml': WITH_PROFILES.replace('    </profiles>', `${pasted}    </profiles>`)});
    const before = readIn(root, 'pom.xml');
    const {code, out} = await cli(root, address, 'init', '--level', 'light', '--yes');
    expect(code).toBe(0);
    expect(out).not.toContain('left out');
    expect(hooksIn(root, 'prek.toml')).toContain('format-maven');
    expect(readIn(root, 'pom.xml').replace(/\s/g, '')).toBe(before.replace(/\s/g, ''));
  });
});

describe('releases', () => {
  const newer = () => changedCatalog(file => {
    file.builds.gradle = file.builds.gradle.replace('8.12.0', '8.99.0');
    file.builds.maven = file.builds.maven.replace('3.12.0', '3.99.0');
  });

  test('an update brings the new text, unless somebody changed the old one', async () => {
    const address = catalogRepository();
    const root = repository({'build.gradle': '', 'pom.xml': POM});
    await cli(root, address, 'init', '--level', 'light', '--yes');
    release(address, NEXT, newer());
    const dry = await cli(root, address, 'update', '--dry-run');
    expect(dry.out).toContain('8.99.0');
    expect(dry.out).toContain('3.99.0');
    writeTree(root, {'pom.xml': readIn(root, 'pom.xml').replace('<ktlint/>', '')});
    const {out} = await cli(root, address, 'update', '--yes');
    expect(out).toContain('pom.xml keeps what somebody changed');
    expect(readIn(root, SCRIPT)).toContain('8.99.0');
    expect(readIn(root, 'pom.xml')).toContain('3.12.0');
  });

  test('one from before the additions still works, and an update adds them', async () => {
    const old = changedCatalog(file => {
      file.format = 1;
      delete file.builds;
      for (const {hooks} of file.profiles) for (const item of hooks) delete item.setup;
    });
    expect(parseCatalog(old).builds).toEqual({});
    const address = tempDir();
    git(address, 'init', '-q');
    release(address, REV, old);
    const root = repository({'build.gradle': ''});
    await cli(root, address, 'init', '--level', 'light', '--yes');
    expect(existsSync(join(root, SCRIPT))).toBe(false);
    release(address, NEXT, CATALOG_TEXT);
    expect((await cli(root, address, 'update', '--yes')).code).toBe(0);
    expect(existsSync(join(root, SCRIPT))).toBe(true);
  });
});

describe('writing and checking', () => {
  test('a failure restores the build files too', async () => {
    const {writeAll} = await import('../src/infra/write.ts');
    const root = repository({'build.gradle': 'a\n', gone: 'b\n', blocker: ''});
    const changes = [
      {path: 'build.gradle', before: 'a\n', after: 'c\n'},
      {path: 'gone', before: 'b\n'},
      {path: 'blocker/file', after: 'x'},
    ];
    expect(() => writeAll(root, changes)).toThrow('every file was left as it was');
    expect(readIn(root, 'build.gradle')).toBe('a\n');
    expect(readIn(root, 'gone')).toBe('b\n');
  });

  test('doctor finds an addition that is gone, and `add` restores it', async () => {
    const address = catalogRepository();
    const root = repository({'build.gradle': "plugins { id 'java' }\n"});
    await cli(root, address, 'init', '--level', 'light', '--yes');
    const ours = readIn(root, 'build.gradle');
    expect((await cli(root, address, 'doctor')).out).not.toContain('no longer in');
    for (const damage of [() => rmSync(join(root, SCRIPT)), () => writeTree(root, {'build.gradle': "plugins { id 'java' }\n"})]) {
      damage();
      const {code, out} = await cli(root, address, 'doctor');
      expect(code).toBe(1);
      expect(out).toContain(`Spotless is no longer in ${SCRIPT}, and format-gradle needs it`);
      expect((await cli(root, address, 'add', 'format-gradle', '--yes')).code).toBe(0);
      expect(readIn(root, 'build.gradle')).toBe(ours);
      expect(existsSync(join(root, SCRIPT))).toBe(true);
    }
  });

  test('doctor finds an addition with damaged marks, and `add` restores it once they are gone', async () => {
    const address = catalogRepository();
    const root = repository({'pom.xml': POM});
    await cli(root, address, 'init', '--level', 'light', '--yes');
    const ours = readIn(root, 'pom.xml');
    writeTree(root, {'pom.xml': ours.replace(/.*git-hooks: end.*\n/, '').replace(/ *<plugin>[\s\S]*<\/plugin>\n/, '')});
    const {code, out} = await cli(root, address, 'doctor');
    expect(code).toBe(1);
    expect(out).toMatch(/format-maven may not find Spotless: .* are damaged/);
    writeTree(root, {'pom.xml': POM});
    expect((await cli(root, address, 'add', 'format-maven', '--yes')).code).toBe(0);
    expect(readIn(root, 'pom.xml')).toBe(ours);
  });

  test("doctor accepts a tool of the project's own", async () => {
    const address = catalogRepository();
    const root = repository({'build.gradle': "plugins { id 'com.diffplug.spotless' version '8' }\n"});
    await cli(root, address, 'init', '--level', 'light', '--yes');
    expect((await cli(root, address, 'doctor')).out).not.toContain('no longer in');
  });
});
