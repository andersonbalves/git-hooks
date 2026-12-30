// The whole frame: state in, elements out. No I/O.
import {Box} from 'ink';
import {effectiveLicense, type Mirror} from '../domain/catalog.ts';
import type {Decision} from '../domain/check.ts';
import {errorsOf} from '../domain/finding.ts';
import {alwaysRuns, argsOf, dependenciesOf, descriptionOf, entryOf, languageOf, nameOf, passesFilenames, stagesOf} from '../domain/hook.ts';
import {shortSha} from '../domain/ids.ts';
import {pinList, upstreamUrl} from '../domain/manifest.ts';
import {proposePinBumps} from '../domain/pins.ts';
import {calVerText, isWorkBranch} from '../domain/release.ts';
import {textLines} from '../domain/text.ts';
import {mayBreak} from '../domain/version.ts';
import {isOutdated} from '../app/check.ts';
import {branchPr, nextStep, type ReleaseOverview} from '../app/release_flow.ts';
import type {Mergeability} from '../infra/github.ts';
import type {Role} from '../theme.ts';
import {newPinIndex, saveIndex, uninstallIndex} from './dialogs.ts';
import {type Action, BINDINGS, type Context, footerActions, keyOf, labelOf, paletteActions, TABS} from './keys.ts';
import {type Area, dimmed, type Line, ListPane, Pane, Row, type Span, span, ThemeContext, wrap} from './pane.tsx';
import {findingDetail} from './session.ts';
import type {EditOverlay, HookRow, MirrorRow, Overlay, State, TreeRow} from './state.ts';

export interface Size {
  columns: number;
  rows: number;
}

const SPINNER = '⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏';

/** Chrome, the active tab and what is open on top of it. */
export function Frame({state, size, tick = 0}: {state: State; size: Size; tick?: number}) {
  const {columns, rows} = size;
  const body = {left: 0, top: 2, width: columns, height: Math.max(3, rows - 4)};
  return (
    <ThemeContext value={state.theme}>
      <Box flexDirection="column" width={columns} height={rows} overflow="hidden">
        <Row line={titleBar(state, tick)} width={columns} bg="bg_title" />
        <TabBar state={state} width={columns} />
        <Box height={Math.max(0, rows - 4)} />
        <Row line={statusLine(state)} width={columns} />
        <Row line={footer(state, columns)} width={columns} />
        <ActiveTab state={state} area={body} />
        {state.overlay && <OverlayView overlay={state.overlay} size={size} />}
      </Box>
    </ThemeContext>
  );
}

function titleBar(state: State, tick: number): Line {
  const {repoName, branch, aheadCommits, openPr, dirty, busy, notice} = state;
  const line = [span('title', ` ${repoName}`), span('muted', ' · '), span('info', branch)];
  if (isWorkBranch(branch) && aheadCommits > 0) {
    line.push(span('success', ` (+${aheadCommits} commit${aheadCommits === 1 ? '' : 's'})`));
  }
  if (openPr !== undefined) line.push(span('key', ` · PR #${openPr}`));
  if (dirty) line.push(span('warning', ' *'));
  if (busy !== undefined) line.push(span('info', `   ${SPINNER[tick % SPINNER.length]} ${busy}`));
  if (notice) line.push(span(notice.role, `   ${notice.text}`));
  return line;
}

function TabBar({state, width}: {state: State; width: number}) {
  const titles = TABS.map((tab, index) => `${index + 1} ${tab[0].toUpperCase()}${tab.slice(1)}  `);
  const used = titles.join('').length;
  return (
    <Box>
      {TABS.map((tab, index) => {
        const active = tab === state.tab;
        const line = [span(active ? 'tab_active_fg' : 'tab', titles[index])];
        return <Row key={tab} line={line} width={titles[index].length} bg={active ? 'tab_active' : 'bg_title'} />;
      })}
      <Row line={[]} width={Math.max(0, width - used)} />
    </Box>
  );
}

function statusLine({checks, exported, log}: State): Line {
  const groups: Line[] = [];
  if (checks.size > 0) {
    const outdated = [...checks.values()].filter(({check}) => isOutdated(check)).length;
    groups.push([span('muted', 'updates: '), span('warning', `${outdated}/${checks.size}`)]);
  }
  const hooks = exported?.hooks.flat().length ?? 0;
  if (hooks > 0) groups.push([span('muted', 'hooks: '), span('base', String(hooks))]);
  const line = groups.flatMap((group, index) => (index === 0 ? group : [span('muted', ' · '), ...group]));
  return log === '' ? line : [...line, span('muted', `  ${log.slice(0, 60)}`)];
}

function footer(state: State, width: number): Line {
  const {overlay, tab, filter, cancel} = state;
  const pair = (action: Action): [string, string] => [keyOf(action), labelOf(action)];
  const items = footerActions(overlay ? 'overlay' : tab).map(pair);
  const pinned: [string, string][] = [];
  if (!overlay) {
    items.push(pair('build'));
    if (state.canFilter() && filter !== '') pinned.push(['esc', 'clear filter']);
    else if (cancel) pinned.push(['esc', 'stop queue']);
    pinned.push(pair('help'), pair('palette'), pair('quit'));
  }
  // The pinned keys always show; the others give way on narrow terminals.
  const widthOf = ([key, label]: [string, string]) => key.length + label.length + 2;
  let free = width - pinned.reduce((sum, item) => sum + widthOf(item), 0);
  const cut = items.findIndex(item => {
    free -= widthOf(item);
    return free < 0;
  });
  const shown = [...(cut < 0 ? items : items.slice(0, cut)), ...pinned];
  return shown.flatMap(([key, label]) => [span('key', ` ${key}`), span('muted', ` ${label}`)]);
}

function ActiveTab({state, area}: {state: State; area: Area}) {
  switch (state.tab) {
    case 'mirrors':
      return <MirrorsTab state={state} area={area} />;
    case 'hooks':
      return <HooksTab state={state} area={area} />;
    case 'doctor':
      return <DoctorTab state={state} area={area} />;
    case 'release':
      return <ReleaseTab state={state} area={area} />;
  }
}

/** Two panes side by side; the first takes `percent` of the width. */
function split(area: Area, percent: number): [Area, Area] {
  const width = Math.round((area.width * percent) / 100);
  return [
    {...area, width},
    {...area, left: area.left + width, width: area.width - width},
  ];
}

function TextPane({area, title, lines}: {area: Area; title: string; lines: Line[]}) {
  return <Pane area={area} title={title} lines={lines.flatMap(line => wrap(line, area.width - 2))} />;
}

const field = (label: string, value: string): Line => [span('muted', `${label.padStart(13)} `), span('base', value)];
const pad = (text: string, width: number): string => text.slice(0, width).padEnd(width);

// --- Mirrors ----------------------------------------------------------------

function MirrorsTab({state, area}: {state: State; area: Area}) {
  const [left, right] = split(area, 56);
  const rows = state.mirrorRows();
  const mirror = rows[state.cursors.mirrors]?.mirror;
  return (
    <>
      <ListPane
        area={left}
        title={mirrorsTitle(state, rows)}
        lines={rows.map(row => mirrorLine(state, row))}
        cursor={state.cursors.mirrors}
        bar
      />
      <TextPane
        area={right}
        title={mirror?.slug ?? 'details'}
        lines={mirror ? mirrorDetails(state, mirror) : [[span('muted', 'no mirrors match the filter')]]}
      />
    </>
  );
}

function mirrorsTitle(state: State, rows: MirrorRow[]): string {
  const title = state.filter === '' ? 'mirrors' : `mirrors /${state.filter}█`;
  const unchecked = rows.filter(({mirror, status}) => mirror.entry.enabled && !status).length;
  if (unchecked > 0) return `${title} · ${unchecked} not checked (ctrl-r)`;
  if (state.checks.size === 0) return title;
  return `${title} · checked ${state.age(Math.min(...[...state.checks.values()].map(checked => checked.at)))}`;
}

const STATUS: Record<Decision['decision'] | 'unchecked', {role: Role; unicode: string; ascii: string}> = {
  update_available: {role: 'warning', unicode: '●', ascii: '!'},
  up_to_date: {role: 'success', unicode: '✓', ascii: '+'},
  unreachable: {role: 'error', unicode: '✗', ascii: 'x'},
  unchecked: {role: 'pending', unicode: '?', ascii: '-'},
};

const toggleIcon = ({symbols}: State, on: boolean): string =>
  symbols === 'unicode' ? (on ? '◉' : '○') : on ? '*' : 'o';

/** A branch keeps its name; what moves is the commit. */
const movesTo = (from: string, to: string, commit?: string | null): string =>
  commit && from === to ? commit.slice(0, 7) : to;

function mirrorLine(state: State, {mirror, status, exported}: MirrorRow): Line {
  const {slug, reference, entry} = mirror;
  if (!entry.enabled) return [dimmed(`${toggleIcon(state, false)} ${pad(slug, 34)}   -   ${reference}`)];
  const {role, [state.symbols]: symbol} = STATUS[status?.decision ?? 'unchecked'];
  const line = [
    span('success', `${toggleIcon(state, true)} `),
    span('base', pad(slug, 34)),
    span('muted', ` ${String(exported).padStart(3)} `),
    span(role, `${symbol} `),
    span('muted', reference),
  ];
  if (status?.decision === 'update_available') {
    line.push(span('warning', ` → ${movesTo(reference, status.target, status.commit)}`));
  }
  if (status?.decision === 'unreachable') line.push(span('error', ' unreachable'));
  return line;
}

function mirrorDetails(state: State, mirror: Mirror): Line[] {
  const {slug, entry, reference, lock} = mirror;
  const checked = state.checks.get(slug);
  const status = checked?.check.status;
  const lines = [
    field('state', entry.enabled ? 'active (space disables)' : 'disabled — local files removed (space enables)'),
    field('upstream', upstreamUrl(entry, slug).replace('https://', '')),
    field('category', entry.category),
    field('pinned at', reference),
  ];
  if (entry.enabled) {
    switch (status?.decision) {
      case 'update_available':
        lines.push(field('target', status.target));
        if (status.date) lines.push(field('released', status.date));
        if (status.commit) lines.push(field('target commit', shortSha(status.commit)));
        break;
      case 'up_to_date':
        lines.push(field('status', 'up to date'));
        break;
      case 'unreachable':
        lines.push(field('unreachable', status.reason));
        break;
      default:
        lines.push(field('status', 'not checked yet (ctrl-r)'));
    }
    if (checked) lines.push(field('checked', state.age(checked.at)));
  }
  if (lock) {
    lines.push(
      field('commit', lock.commit === undefined ? 'unknown' : shortSha(lock.commit)),
      field('synced', lock.synced ?? 'unknown'),
      field('branch', lock.branch ?? 'unknown'),
      field('files', String(lock.files.size)),
    );
  }
  const exported = state.mirrorRows().find(row => row.mirror === mirror)?.exported ?? 0;
  lines.push(field('license', effectiveLicense(mirror) ?? 'unknown'), [], field('hooks', String(exported)));

  const bumps = status?.decision === 'update_available' ? proposePinBumps(entry.pins, reference, status.target) : [];
  const section = (title: string, items: Line[]) => {
    if (items.length > 0) lines.push([span('help_group', title)], ...items);
  };
  section(
    'pins',
    [...entry.pins].map(([hook, pin]) => {
      const bump = bumps.find(bump => bump.hook === hook);
      const to = bump ? ` → ${pinList(bump.to).join(', ')}` : '';
      return [span('base', `  ${hook}: `), span('muted', pinList(pin).join(', ')), span('success', to)];
    }),
  );
  section(
    'disabled hooks',
    entry.disabledHooks.map(hook => [span('muted', `  ${hook}`)]),
  );
  section(
    'dropped',
    entry.drop.map(({id, reason}) => [span('base', `  ${id}`), span('muted', ` — ${reason ?? 'no reason'}`)]),
  );
  return lines;
}

// --- Hooks ------------------------------------------------------------------

function HooksTab({state, area}: {state: State; area: Area}) {
  const [left, right] = split(area, 45);
  const tree = state.hooksTree();
  const row = tree[state.cursors.hooks];
  // Category totals, because folded groups hide their hooks from the tree.
  const tops = tree.filter(row => row.kind === 'group' && row.depth === 0) as Extract<TreeRow, {kind: 'group'}>[];
  const total = tops.reduce((sum, top) => sum + top.count, 0);
  const active = tops.reduce((sum, top) => sum + top.active, 0);
  const counts = active === total ? `(${total})` : `(${active}/${total} active)`;
  return (
    <>
      <ListPane
        area={left}
        title={state.filter === '' ? `hooks ${counts}` : `hooks /${state.filter}█ ${counts}`}
        lines={tree.map(row => treeLine(state, row))}
        cursor={state.cursors.hooks}
        bar
      />
      <TextPane
        area={right}
        title="hook"
        lines={
          row?.kind === 'hook'
            ? hookDetails(row)
            : [[span('muted', 'select a hook; enter folds/unfolds groups, space enables/disables')]]
        }
      />
    </>
  );
}

function treeLine(state: State, row: TreeRow): Line {
  if (row.kind === 'hook') {
    const icon = toggleIcon(state, row.enabled);
    const name = pad(row.hook.id, 32);
    const language = languageOf(row.hook);
    if (!row.enabled) return [dimmed(`    ${icon} ${name} ${language}`)];
    return [span('success', `    ${icon} `), span('base', `${name} `), span('muted', language)];
  }
  const {label, depth, folded, count, active} = row;
  const name = `${'  '.repeat(depth)}${folded ? '▸' : '▾'} ${label}`;
  if (active === 0) return [dimmed(`${name}  0/${count}`)];
  return [span('header', name), span('muted', active === count ? `  ${count}` : `  ${active}/${count}`)];
}

function hookDetails({hook, enabled, source, mirror, label}: HookRow): Line[] {
  const dependencies = dependenciesOf(hook);
  return [
    [span('title', hook.id)],
    [span('muted', nameOf(hook))],
    [],
    field(
      'state',
      enabled ? 'active (space disables)' : 'disabled — excluded from generated catalog (space enables)',
    ),
    field('description', descriptionOf(hook)),
    field('language', languageOf(hook)),
    field('entry', [entryOf(hook), ...argsOf(hook)].filter(Boolean).join(' ')),
    field('stages', stagesOf(hook).join(', ') || 'all'),
    field('pass_filenames', String(passesFilenames(hook))),
    field('always_run', String(alwaysRuns(hook))),
    ...(mirror
      ? [field('source', `${label} (${mirror.reference})`), field('license', effectiveLicense(mirror) ?? '')]
      : [field('source', 'original, proprietary')]),
    ...(dependencies.length > 0 ? [[span('help_group', 'installs')]] : []),
    ...dependencies.map(dependency => [span('base', `  ${dependency}`)]),
    [],
    field('directory', source.rel),
  ];
}

// --- Doctor -----------------------------------------------------------------

function DoctorTab({state, area}: {state: State; area: Area}) {
  const [left, right] = split(area, 56);
  const findings = state.doctor ?? [];
  const errors = errorsOf(findings).length;
  const selected = findings[state.cursors.doctor];
  return (
    <>
      <ListPane
        area={left}
        title={
          state.doctor
            ? `doctor — ${errors} errors, ${findings.length - errors} warnings`
            : 'doctor — press ctrl-r in this tab to run the checks'
        }
        lines={findings.map(({severity, subject, message}) => [
          span(severity, severity.padEnd(8)),
          span('muted', `${subject} `),
          span('base', textLines(message)[0] ?? ''),
        ])}
        cursor={state.cursors.doctor}
      />
      <TextPane
        area={right}
        title="finding"
        lines={selected ? findingDetail(selected).map(text => [span('base', text)]) : []}
      />
    </>
  );
}

// --- Release ----------------------------------------------------------------

const MERGEABILITY: Record<Mergeability, Span> = {
  mergeable: span('success', 'mergeable'),
  conflicting: span('error', 'conflicting'),
  unknown: span('muted', 'checking'),
};

function ReleaseTab({state, area}: {state: State; area: Area}) {
  const [left, right] = split(area, 56);
  const {release} = state;
  const changelog = textLines(release?.changelog ?? '').slice(state.cursors.release);
  return (
    <>
      <TextPane
        area={left}
        title={state.releaseLoading ? 'release · reading git and GitHub…' : 'release'}
        lines={release ? releaseLines(release) : []}
      />
      <TextPane
        area={right}
        title={release ? 'changelog preview (↑↓)' : 'changelog'}
        lines={changelog.map(text => [span(text.startsWith('#') ? 'help_group' : 'base', text)])}
      />
    </>
  );
}

function releaseLines(release: ReleaseOverview): Line[] {
  const {branch, dirty, commits, unpushed, openPrs, version, changelog, githubError} = release;
  const step = nextStep(release).kind;
  const [role, prefix]: [Role, string] =
    step === 'blocked' ? ['error', 'blocked'] : step === 'nothing' ? ['muted', 'next'] : ['key', 'enter'];
  const lines = [[span(role, ` ${prefix} → `), span('base', describeStep(release))], [], field('branch', branch)];
  if (dirty) lines.push(field('working tree', 'uncommitted changes'));
  if (changelog !== '') lines.push(field('next version', calVerText(version)));
  if (githubError !== undefined) lines.push(field('GitHub', githubError));
  lines.push([]);
  if (openPrs.length > 0) {
    lines.push([span('help_group', 'open pull requests')]);
    for (const {number, headRef, author, mergeable} of openPrs) {
      lines.push([
        span('key', `  #${number} `),
        span('info', `${headRef} `),
        span('muted', `@${author} `),
        MERGEABILITY[mergeable],
      ]);
    }
    lines.push([]);
  }
  if (commits.length > 0) {
    lines.push([span('help_group', `commits — ${commits.length} ahead of main, ${unpushed} not pushed`)]);
    // Newest first, so what is still local is always on screen.
    for (const [index, subject] of commits.toReversed().entries()) {
      const state = index < unpushed ? span('warning', '  local  ') : span('success', '  pushed ');
      lines.push([state, span('base', subject)]);
    }
  }
  return lines;
}

/** What the next step does, in one sentence. */
function describeStep(release: ReleaseOverview): string {
  const step = nextStep(release);
  const pr = branchPr(release);
  const version = calVerText(release.version);
  switch (step.kind) {
    case 'commit_pending':
      return 'commit the pending catalog change';
    case 'publish_unfinished': {
      const {unfinished} = release;
      if (!unfinished) return 'publish the unfinished release';
      return `publish ${calVerText(unfinished.version)}: PR #${unfinished.number} was merged but never tagged`;
    }
    case 'finalize_branch':
      return pr
        ? `push ${release.unpushed} commit(s) and update PR #${pr.number}`
        : `push the branch and open a PR with ${release.commits.length} commit(s)`;
    case 'release':
      return `release ${version} by merging PR #${step.number}`;
    case 'choose_release':
      return `choose which of the ${release.openPrs.length} open PRs to release`;
    case 'blocked':
      return step.reason;
    case 'nothing':
      return 'nothing to release yet; bump a mirror first (alt-1, then ctrl-b or ctrl-a)';
  }
}

// --- Overlays ---------------------------------------------------------------

/** An area centered on the screen, sized in percent of it. */
function centered({columns, rows}: Size, width: number, height: number): Area {
  const axis = (cells: number, percent: number): [number, number] => {
    const start = Math.round((cells * Math.floor((100 - percent) / 2)) / 100);
    return [start, Math.min(cells - start, Math.max(3, Math.round((cells * percent) / 100)))];
  };
  const [left, w] = axis(columns, width);
  const [top, h] = axis(rows, height);
  return {left, top, width: w, height: h};
}

function OverlayView({overlay, size}: {overlay: Overlay; size: Size}) {
  switch (overlay.kind) {
    case 'help':
      return <ScrollPane area={centered(size, 70, 85)} title="help — ↑↓ scroll, esc closes" lines={helpLines()} scroll={overlay.scroll} />;
    case 'palette':
      return (
        <ListPane
          overlay
          area={centered(size, 58, 50)}
          title="command palette — esc closes, enter runs"
          header={[[span('key', ':'), span('base', `${overlay.query}█`)]]}
          lines={paletteActions(overlay.query).map(actionLine)}
          cursor={overlay.cursor}
        />
      );
    case 'themes':
      return (
        <ListPane
          overlay
          area={centered(size, 40, 30)}
          title="theme — enter applies, esc cancels"
          lines={overlay.names.map((name, index) => [
            span('key', name),
            span('success', index === overlay.cursor ? '  ← preview' : ''),
          ])}
          cursor={overlay.cursor}
        />
      );
    case 'targets':
      return (
        <ListPane
          overlay
          area={centered(size, 68, 62)}
          title={`bump ${overlay.slug} — choose target`}
          header={[[span('help_group', 'pick the version to move to')]]}
          lines={overlay.options.map(({name, commit}, index) => [
            span('base', `  ${name}`),
            span('muted', commit === undefined ? '' : `  ${shortSha(commit)}`),
            span('success', index === overlay.cursor ? '  ←' : ''),
          ])}
          cursor={overlay.cursor}
        />
      );
    case 'preview':
      return <PreviewView overlay={overlay} size={size} />;
    case 'queue':
      return <QueueView overlay={overlay} size={size} />;
    case 'prs':
      return (
        <ListPane
          overlay
          area={centered(size, 76, 55)}
          title="Generate Release — select open PR targeting `main` (enter previews, esc cancels)"
          lines={overlay.prs.map(({number, headRef, author, mergeable, title}) => [
            span('key', ` #${String(number).padEnd(5)}`),
            span('info', `${headRef.padEnd(18)} `),
            span('muted', `@${author.padEnd(12)} `),
            {...MERGEABILITY[mergeable], text: `[${MERGEABILITY[mergeable].text.padEnd(11)}] `},
            span('base', title),
          ])}
          cursor={overlay.cursor}
        />
      );
    case 'add':
      return <AddView overlay={overlay} size={size} />;
    case 'edit':
      return <EditView overlay={overlay} size={size} />;
    case 'confirm':
      return <ConfirmView overlay={overlay} size={size} />;
    case 'reader': {
      const area = centered(size, 75, 80);
      const roleOf = (text: string): Role =>
        text.startsWith('+') ? 'diff_add' : text.startsWith('-') ? 'diff_remove' : 'base';
      const lines = overlay.lines.map(text => [span(roleOf(text), text)]);
      const title = `${overlay.title} — ↑↓/pgup/pgdn scrolls, esc closes`;
      return <ScrollPane area={area} title={title} lines={lines} scroll={overlay.scroll} />;
    }
  }
}

/** An overlay of text, from line `scroll` on. */
function ScrollPane({area, title, lines, scroll}: {area: Area; title: string; lines: Line[]; scroll: number}) {
  return (
    <Pane
      overlay
      area={area}
      title={title}
      lines={lines.slice(scroll).flatMap(line => wrap(line, area.width - 2))}
      scroll={{length: lines.length, position: scroll}}
    />
  );
}

function actionLine(action: Action): Line {
  const key = keyOf(action);
  return [
    key === '' ? span('muted', '    palette') : span('key', `  ${key.padStart(9)}`),
    span('base', `  ${labelOf(action)}`),
  ];
}

function helpLines(): Line[] {
  const group = (title: string, context: Context): Line[] => [
    [span('help_group', title)],
    ...BINDINGS[context].map(actionLine),
  ];
  const [first, ...global] = group('navigate & tabs', 'global');
  return [
    first,
    [span('key', '       type'), span('base', '  filter mirrors/hooks directly (backspace edits, esc clears)')],
    ...global,
    ...group('mirrors', 'mirrors'),
    ...group('hooks', 'hooks'),
    ...group('doctor', 'doctor'),
    ...group('release', 'release'),
    ...group('release workflow (ctrl-p palette)', 'workflow'),
    [span('help_group', 'symbols')],
    ...[
      ['● / !', 'an update is available upstream'],
      ['✓ / +', 'up to date with the pinned ref'],
      ['✗ / x', 'upstream could not be reached'],
      ['? / -', 'not checked yet'],
    ].map(([symbol, meaning]) => [span('key', symbol), span('muted', `  ${meaning}`)]),
  ];
}

const checkbox = (on: boolean): Span => (on ? span('success', '[x]') : span('muted', '[ ]'));

function PreviewView({overlay, size}: {overlay: Extract<Overlay, {kind: 'preview'}>; size: Size}) {
  const {slug, target, subject, bumps, cursor} = overlay;
  return (
    <ListPane
      overlay
      area={centered(size, 68, 62)}
      title={`bump ${slug} → ${target.name}`}
      header={[
        [span('muted', 'commit  '), span('warning', subject)],
        [],
        [span('help_group', 'pin bumps in config/mirrors.yaml')],
        ...(bumps.length === 0 ? [[span('muted', '  (no tracked pins changed)')]] : []),
      ]}
      lines={bumps.map(({hook, from, to, accepted}) => [
        checkbox(accepted),
        span('base', ` ${hook} `),
        span('muted', pinList(from).join(', ')),
        span('success', ` → ${pinList(to).join(', ')}`),
      ])}
      footer={[
        [],
        [span('muted', 'if upstream added unpinned hooks, files stay on feat/YYYYMMDD for `commit`.')],
        [],
        [span('key', 'enter apply & commit · space toggle pin · v other tag · esc cancel')],
      ]}
      cursor={cursor}
    />
  );
}

function QueueView({overlay, size}: {overlay: Extract<Overlay, {kind: 'queue'}>; size: Size}) {
  const {items, cursor} = overlay;
  const accepted = items.filter(item => item.accepted).length;
  return (
    <ListPane
      overlay
      area={centered(size, 80, 70)}
      title={`bump queue — ${accepted} of ${items.length} mirrors, one commit each`}
      lines={items.map(({plan: {slug, from, to, targetCommit, pinBumps}, accepted}) => [
        span('base', ' '),
        checkbox(accepted),
        span('base', ` ${slug.padEnd(36)}`),
        span('muted', from),
        span('warning', ` → ${movesTo(from, to, targetCommit)}`),
        span('muted', pinBumps.length === 0 ? '' : `  +${pinBumps.length} pin${pinBumps.length === 1 ? '' : 's'}`),
        span('error', mayBreak(from, to) ? '  may break' : ''),
      ])}
      footer={[[], [span('key', ' enter bumps in sequence · space toggles · ctrl-d diff · esc cancels')]]}
      cursor={cursor}
    />
  );
}

function inputLine(label: string, text: string, focused: boolean): Line {
  return [span('muted', `${focused ? '> ' : '  '}${label}`), span('base', `${text}${focused ? '█' : ''}`)];
}

function AddView({overlay, size}: {overlay: Extract<Overlay, {kind: 'add'}>; size: Size}) {
  const {fields, focus, error} = overlay;
  const labels = ['<owner>/<repo>', 'category', 'ref (empty=new)'];
  const area = centered(size, 55, 32);
  const last = error === undefined ? span('muted', 'tab cycles · enter adds · esc cancels') : span('error', error);
  const lines = [...fields.map((text, index) => inputLine(labels[index].padEnd(16), text, index === focus)), [], [last]];
  return <Pane overlay area={area} title="install a mirror" lines={lines.flatMap(line => wrap(line, area.width - 2))} />;
}

function EditView({overlay, size}: {overlay: EditOverlay; size: Size}) {
  const {slug, fields, hooks, focus, error} = overlay;
  const input = (index: number, label: string, prefix = '') =>
    inputLine(label, `${prefix}${fields[index]}`, index === focus);
  const button = (index: number, role: Role, text: string): Line => [
    span('muted', index === focus ? '> ' : '  '),
    span(role, `[ ${text} ]`),
  ];
  // Every line with the focus stop it belongs to, if any.
  const lines: [Line, number?][] = [
    [input(0, 'ref'.padEnd(11)), 0],
    [input(1, 'license'.padEnd(11)), 1],
    [[]],
    [[span('help_group', 'pins — ctrl-d removes focused, empty value clears')]],
    ...hooks.map((hook, index): [Line, number] => [input(index + 2, hook.padEnd(34)), index + 2]),
    [input(newPinIndex(overlay), 'new pin'.padEnd(11), 'hook: req — '), newPinIndex(overlay)],
    [[]],
    [[span('help_group', 'actions')]],
    [button(saveIndex(overlay), 'success', 'save changes'), saveIndex(overlay)],
    [button(uninstallIndex(overlay), 'error', `uninstall ${slug}`), uninstallIndex(overlay)],
    [[]],
    [
      [
        error === undefined
          ? span('muted', 'tab/↑↓ navigate · ctrl-n add pin · ctrl-x uninstall · enter confirm · esc close')
          : span('error', error),
      ],
    ],
  ];
  return (
    <ListPane
      overlay
      area={centered(size, 62, 72)}
      title={`mirror — ${slug}`}
      lines={lines.map(([line]) => line)}
      cursor={lines.findIndex(([, stop]) => stop === focus)}
      highlight={focus >= saveIndex(overlay)}
    />
  );
}

function ConfirmView({overlay, size}: {overlay: Extract<Overlay, {kind: 'confirm'}>; size: Size}) {
  const {title, lines, scroll} = overlay;
  if (lines.length <= 8) {
    const area = centered(size, 62, 36);
    const text = [...lines.map(line => [span('base', line)]), [], [span('key', 'enter confirms · esc cancels')]];
    return <Pane overlay area={area} title={title} lines={text.flatMap(line => wrap(line, area.width - 2))} />;
  }
  const roleOf = (text: string): Role =>
    /^###? /.test(text) ? 'help_group' : text.startsWith('- ') ? 'base' : 'muted';
  return (
    <ScrollPane
      area={centered(size, 76, 80)}
      title={`${title} — ↑↓/pgup/pgdn scroll · enter confirms · esc cancels`}
      lines={lines.map(text => [span(roleOf(text), text)])}
      scroll={scroll}
    />
  );
}
