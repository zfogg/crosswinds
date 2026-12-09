const root = document.querySelector('#content');
const parts = location.pathname.split('/').filter(Boolean);
const params = new URLSearchParams(location.search);
const selected = params.get('season');

function add(parent, tag, text, attributes = {}) {
  const element = document.createElement(tag);
  if (text != null) element.textContent = text;
  for (const [name, value] of Object.entries(attributes)) element.setAttribute(name, value);
  parent.append(element);
  return element;
}

async function get(path) {
  const response = await fetch(path, { headers: { Accept: 'application/json' } });
  if (!response.ok) throw new Error(response.status === 404 ? 'This page is unavailable.' : 'Could not load Campaign results.');
  return response.json();
}

function section(title) {
  document.title = title + ' · Crosswinds';
  root.replaceChildren();
  if (['players', 'matches'].includes(parts[0])) {
    const fallback = pageLink('/standings', { season: selected });
    const origin = document.referrer && new URL(document.referrer);
    const labels = { standings: 'standings', players: 'profile', matches: 'match' };
    const previousPage = origin && origin.pathname.split('/')[1];
    const label = origin && origin.origin === location.origin && origin.href !== location.href && Object.hasOwn(labels, previousPage)
      ? labels[previousPage] : null;
    const back = add(root, 'a', 'Back to ' + (label || 'standings'), { class: 'back', href: label ? origin.pathname + origin.search : fallback });
    if (label && history.length > 1) back.addEventListener('click', (event) => {
      if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
      event.preventDefault();
      history.back();
    });
  }
  add(root, 'h1', title);
}

function pageLink(path, values = {}) {
  const query = new URLSearchParams(Object.entries(values).filter(([, value]) => value != null && value !== ''));
  return path + (query.size ? '?' + query : '');
}

const link = (parent, text, href) => add(parent, 'a', text, { href });
const playerPath = (tag) => pageLink('/players/' + encodeURIComponent(tag), { season: selected });
const matchPath = (id, season = selected) => pageLink('/matches/' + encodeURIComponent(id), { season });
const date = (time) => new Date(time).toLocaleString();
const seasonName = (id) => String(id).slice(0, -1) + ' · Season ' + String(id).slice(-1);

function avatar(parent, handle, large = false) {
  const path = '/standings/assets/icon/v3/' + encodeURIComponent(handle);
  return add(parent, 'img', null, {
    class: large ? 'avatar avatar-profile' : 'avatar', alt: '',
    src: path + '/128', srcset: path + '/128 1x, ' + path + '/256 2x',
  });
}

function clock(tick) {
  const seconds = Math.floor(tick / 60);
  return Math.floor(seconds / 60) + ':' + String(seconds % 60).padStart(2, '0');
}

function table(labels, className) {
  const table = add(root, 'table', null, { class: className });
  const headings = add(add(table, 'thead'), 'tr');
  for (const label of labels) add(headings, 'th', label, { scope: 'col' });
  return add(table, 'tbody');
}

async function standings() {
  const [seasons, page] = await Promise.all([get('/v1/seasons'), get('/v1/standings?' + params)]);
  section('Campaign leaderboard');
  const form = add(root, 'form', null, { action: '/standings' });
  const season = add(add(form, 'label', 'Season'), 'select', null, { name: 'season' });
  for (const item of seasons) {
    add(season, 'option', seasonName(item.id) + (item.finalized ? ' (final)' : ''), { value: item.id });
  }
  season.value = page.season;
  const search = add(add(form, 'label', 'Find a player'), 'input', null,
    { name: 'search', type: 'search', maxlength: 64, placeholder: 'Display name or full handle' });
  search.value = params.get('search') || '';
  add(form, 'button', 'Search', { type: 'submit' });
  if (!page.rows.length) {
    const empty = add(root, 'div', null, { class: 'empty' });
    add(empty, 'p', search.value ? 'No players matched that search.' : 'Nobody has placed in this season yet.');
    if (search.value) add(empty, 'a', 'Clear search', { class: 'clear', href: pageLink('/standings', { season: page.season }) });
  } else {
    const body = table(['Rank', 'Player', 'Score', 'W–L'], 'standings-table');
    for (const row of page.rows) {
      const tr = add(body, 'tr');
      add(tr, 'td', row.rank ?? (row.wins + row.losses) + '/' + page.placement_matches, { class: 'rank' });
      const entry = add(add(tr, 'td'), 'div', null, { class: 'player-cell' });
      avatar(entry, row.handle);
      link(entry, row.handle, pageLink('/players/' + encodeURIComponent(row.public_tag), { season: page.season }));
      add(tr, 'td', row.score);
      add(tr, 'td', row.wins + '–' + row.losses);
    }
  }
  if (page.offset === 0 && !page.has_more) return;
  const nav = add(root, 'nav', null, { 'aria-label': 'Standings pages' });
  const target = (offset) => pageLink('/standings', { season: page.season, search: search.value, offset });
  if (page.offset > 0) link(nav, 'Previous page', target(Math.max(0, page.offset - 25)));
  if (page.has_more) link(nav, 'Next page', target(page.offset + 25));
}

async function player() {
  const profile = await get(pageLink('/v1/players/' + encodeURIComponent(parts[1]), { season: selected }));
  section(profile.handle);
  const title = root.querySelector('h1');
  const identity = document.createElement('div');
  identity.className = 'profile-title';
  title.before(identity);
  avatar(identity, profile.handle, true);
  identity.append(title);
  const recent = profile.recent ?? {};
  const matchCount = (recent.wins ?? 0) + (recent.losses ?? 0);
  const tracked = recent.tracked_matches ?? 0;
  const stats = add(root, 'section', null, { class: 'data-card' });
  add(stats, 'h2', 'Campaign · Last 30 days');
  const seconds = recent.playtime_seconds ?? 0;
  metrics(stats, [
    ['Matches', matchCount],
    ['Win–loss', (recent.wins ?? 0) + '–' + (recent.losses ?? 0)],
    ['Kills / Deaths / Assists', tracked ? [recent.kills, recent.deaths, recent.assists].join(' / ') : '—'],
    ['Playtime', tracked ? Math.floor(seconds / 3600) + 'h ' + Math.floor(seconds / 60) % 60 + 'm' : '—'],
  ]);
  if (tracked < matchCount) add(stats, 'p', 'Combat and playtime recorded for ' + tracked + ' of ' + matchCount + ' matches.', { class: 'muted' });
  const record = add(root, 'section', null, { class: 'data-card' });
  add(record, 'h2', 'Campaign record');
  const season = profile.standing;
  if (season) {
    metrics(record, [['Season rank', season.rank ?? 'Placing'], ['Score', season.score], ['Season win–loss', season.wins + '–' + season.losses]]);
  } else add(record, 'p', 'No standings for this season.');
  add(record, 'p', profile.wins + ' wins · ' + profile.losses + ' losses overall');
  relationships(profile.relationships, profile.arena_relationships);
  add(root, 'h2', 'Match history');
  if (!profile.matches.length) { add(root, 'p', 'No published matches yet.'); return; }
  const list = add(root, 'ul', null, { class: 'match-list', role: 'list' });
  for (const match of profile.matches) {
    const item = link(add(list, 'li'), null, matchPath(match.match_id, selected ?? match.season));
    const outcome = match.player_won === true ? 'Victory' : match.player_won === false ? 'Defeat' : match.winner + ' won';
    const color = match.player_won === true ? 'victory' : match.player_won === false ? 'defeat' : 'muted';
    const info = add(item, 'span', null, { class: 'history-entry' });
    add(info, 'strong', outcome, { class: color });
    add(info, 'span', [match.mode ?? 'Campaign', match.map_name ?? 'Map unavailable', match.hero_name ?? 'Hero unavailable'].join(' · '), { class: 'muted' });
    add(item, 'time', date(match.recorded_at), { class: 'muted', datetime: match.recorded_at });
  }
}

function relationships(campaign, arena) {
  const section = add(root, 'section', null, { 'aria-labelledby': 'connections-title' });
  add(section, 'h2', 'Connections', { id: 'connections-title' });
  const tablist = add(section, 'div', null, { class: 'connection-tabs', role: 'tablist', 'aria-label': 'Connection mode' });
  const tabs = [];
  const panes = [];
  function select(index, focus = false) {
    for (const [i, tab] of tabs.entries()) {
      tab.setAttribute('aria-selected', String(i === index));
      tab.tabIndex = i === index ? 0 : -1;
      panes[i].hidden = i !== index;
    }
    if (focus) tabs[index].focus();
  }
  for (const [index, [label, data, hint]] of [
    ['Campaign', campaign ?? {}, 'Campaign and parties from the last 180 days. Recent play counts more.'],
    ['Arena', arena, arena ? 'Arena matchmaking from the last 180 days. Recent play counts more.'
      : 'Arena rankings are unavailable from this server.'],
  ].entries()) {
    const key = label.toLowerCase();
    const tab = add(tablist, 'button', label, {
      id: 'connections-tab-' + key, role: 'tab', type: 'button', 'aria-controls': 'connections-panel-' + key,
    });
    const pane = add(section, 'div', null, {
      id: 'connections-panel-' + key, role: 'tabpanel', 'aria-labelledby': tab.id, tabindex: '0',
    });
    tabs.push(tab);
    panes.push(pane);
    add(pane, 'p', hint, { class: 'muted' });
    connectionLists(pane, data);
    tab.addEventListener('click', () => select(index));
    tab.addEventListener('keydown', (event) => {
      let next;
      if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') next = (index + 1) % tabs.length;
      else if (event.key === 'Home') next = 0;
      else if (event.key === 'End') next = tabs.length - 1;
      else return;
      event.preventDefault();
      select(next, true);
    });
  }
  select(0);
}

function connectionLists(pane, data) {
  const columns = add(pane, 'div', null, { class: 'paired-cards' });
  for (const [key, title, empty] of [
    ['besties', 'Besties', 'No recent players qualify yet.'],
    ['haters', 'Haters', 'No recent opponents qualify yet.'],
  ]) {
    const card = add(columns, 'section', null, { class: 'data-card connections ' + key });
    add(card, 'h3', title);
    const rows = data?.[key] ?? [];
    if (!rows.length) add(card, 'p', data ? empty : 'No rankings available.', { class: 'muted' });
    const list = add(card, 'ul', null, { class: 'player-list', role: 'list' });
    for (const [index, row] of rows.entries()) {
      const detail = key === 'besties'
        ? row.shared_assists + ' shared assists · ' + row.party_occasions + ' parties'
        : row.opposing_matches + ' matches against · ' + row.kills + ' kills / ' + row.deaths + ' deaths';
      playerRow(list, row.public_tag, row.handle, detail, index + 1);
    }
  }
}

function playerRow(list, tag, handle, detail, rank) {
  const row = add(list, 'li');
  const entry = tag ? link(row, null, playerPath(tag)) : add(row, 'div');
  entry.className = 'player-cell';
  if (rank != null) add(entry, 'span', rank, { class: 'connection-rank', 'aria-label': 'Rank ' + rank });
  if (tag && handle) avatar(entry, handle);
  const identity = add(entry, 'span');
  add(identity, 'strong', handle ?? 'Unclaimed player');
  add(identity, 'span', detail, { class: 'muted' });
}

function matchRoster(match) {
  const section = add(root, 'section', null, { 'aria-labelledby': 'roster-title' });
  add(section, 'h2', 'Players', { id: 'roster-title' });
  const columns = add(section, 'div', null, { class: 'paired-cards' });
  for (const team of ['Tide', 'Gale']) {
    const won = team === match.summary.winner;
    const card = add(columns, 'section', null, { class: 'data-card' });
    add(card, 'h3', team + (won ? ' · Victory' : ' · Defeat'), { class: won ? 'victory' : 'defeat' });
    const seats = match.seats.filter((seat) => seat.team === team);
    if (!seats.length) add(card, 'p', 'No roster available.', { class: 'muted' });
    const list = add(card, 'ul', null, { class: 'player-list', role: 'list' });
    for (const seat of seats) {
      const delta = seat.score_after == null || seat.score_before == null ? null : seat.score_after - seat.score_before;
      const record = seat.kda && [seat.kda.kills, seat.kda.deaths, seat.kda.assists].join('/') + ' K/D/A';
      const detail = [seat.role, seat.hero_name ?? 'Hero unavailable', record,
        delta != null && (delta >= 0 ? '+' : '') + delta + ' score'].filter(Boolean).join(' · ');
      playerRow(list, seat.player, seat.handle, detail);
    }
  }
}

function metrics(section, values) {
  const stats = add(section, 'dl', null, { class: 'profile-stats' });
  for (const [label, value] of values) {
    const group = add(stats, 'div');
    add(group, 'dt', label);
    add(group, 'dd', value);
  }
}

async function match() {
  const match = await get('/v1/matches/' + encodeURIComponent(parts[1]));
  section(match.summary.winner + ' won');
  add(root, 'p', [match.summary.map_name, date(match.summary.recorded_at)].filter(Boolean).join(' · '), { class: 'muted' });
  matchRoster(match);
  if (match.summary.mode === 'Arena') return;
  const card = add(root, 'section', null, { class: 'data-card bridge-card', 'aria-labelledby': 'bridge-title' });
  add(card, 'h2', 'Bridge Stories', { id: 'bridge-title' });
  if (!match.bridge_story) {
    add(card, 'p', 'Bridge details are unavailable for this match.');
  } else if (!match.bridge_story.length) {
    add(card, 'p', 'The bridge stayed closed.');
  } else {
    const pane = add(card, 'div', null, { class: 'bridge-scroll', tabindex: '0', role: 'region', 'aria-label': 'Bridge timeline' });
    const list = add(pane, 'ol', null, { class: 'openings', role: 'list' });
    for (const opening of match.bridge_story) {
      const article = add(add(list, 'li'), 'article');
      add(article, 'h3', clock(opening.opened) + ' · ' + opening.team + ' opened the bridge');
      const events = opening.crossings.map((crossing, index) => ({
        ...crossing, text: crossing.team + (index === 0 ? ' crossed first' : ' completed its first crossing') +
          (opening.closed != null && (crossing.tick > opening.closed ||
            (crossing.tick === opening.closed && crossing.ordinal > (opening.closed_ordinal ?? 0))) ? ' after closing' : ''),
      })).concat(opening.towers.map((tower) => ({
        ...tower, text: tower.team + ' lost its ' + tower.lane + ' ' + tower.line + ' tower',
      })));
      if (opening.closed != null) events.push({ tick: opening.closed, ordinal: opening.closed_ordinal ?? -1, text: 'The bridge closed' });
      events.sort((a, b) => a.tick - b.tick || a.ordinal - b.ordinal);
      if (events.length) {
        const timeline = add(article, 'ul', null, { class: 'events', role: 'list' });
        for (const event of events) {
          const row = add(timeline, 'li', null, { class: 'event' });
          add(row, 'time', clock(event.tick), { datetime: 'PT' + Math.floor(event.tick / 60) + 'S' });
          add(row, 'span', event.text);
        }
      }
      if (!opening.crossings.length) add(article, 'p', 'Neither team completed a crossing.', { class: 'muted' });
    }
  }
}

const load = parts[0] === 'players' ? player : parts[0] === 'matches' ? match : standings;
try { await load(); }
catch (error) {
  section(error.message);
  if (!root.querySelector('.back')) link(root, 'Reload standings', '/standings');
} finally { root.removeAttribute('aria-busy'); }
