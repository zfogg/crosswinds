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
  add(root, 'h1', title);
}

function pageLink(path, values = {}) {
  const query = new URLSearchParams(Object.entries(values).filter(([, value]) => value != null && value !== ''));
  return path + (query.size ? '?' + query : '');
}

const link = (parent, text, href) => add(parent, 'a', text, { href });
const playerPath = (tag) => pageLink('/players/' + encodeURIComponent(tag), { season: selected });
const matchPath = (id) => '/matches/' + encodeURIComponent(id);
const date = (time) => new Date(time).toLocaleString();
const seasonName = (id) => String(id).slice(0, -1) + ' · Season ' + String(id).slice(-1);

function clock(tick) {
  const seconds = Math.floor(tick / 60);
  return Math.floor(seconds / 60) + ':' + String(seconds % 60).padStart(2, '0');
}

function table(labels) {
  const table = add(root, 'table');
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
    add(root, 'p', search.value ? 'No players matched that search.' : 'Nobody has placed in this season yet.');
  } else {
    const body = table(['Rank', 'Player', 'Score', 'W–L']);
    for (const row of page.rows) {
      const tr = add(body, 'tr');
      add(tr, 'td', row.rank ?? (row.wins + row.losses) + '/' + page.placement_matches);
      link(add(tr, 'td'), row.handle, playerPath(row.public_tag));
      add(tr, 'td', row.score);
      add(tr, 'td', row.wins + '–' + row.losses);
    }
  }
  const nav = add(root, 'nav', null, { 'aria-label': 'Standings pages' });
  const target = (offset) => pageLink('/standings', { season: page.season, search: search.value, offset });
  if (page.offset > 0) link(nav, 'Previous page', target(Math.max(0, page.offset - 25)));
  if (page.has_more) link(nav, 'Next page', target(page.offset + 25));
}

async function player() {
  const profile = await get(pageLink('/v1/players/' + encodeURIComponent(parts[1]), { season: selected }));
  section(profile.handle);
  const season = profile.standing;
  if (season) {
    const placement = season.rank == null ? 'Placing · ' + (season.wins + season.losses) + '/10' : 'Rank ' + season.rank;
    add(root, 'p', placement + ' · Score ' + season.score + ' · ' + season.wins + '–' + season.losses + ' this season');
  } else add(root, 'p', 'No standings for this season.');
  add(root, 'p', profile.wins + ' wins · ' + profile.losses + ' losses across Campaign');
  add(root, 'h2', 'Recent matches');
  if (!profile.matches.length) { add(root, 'p', 'No published matches yet.'); return; }
  const list = add(root, 'ul');
  for (const match of profile.matches) {
    link(add(list, 'li'), date(match.recorded_at) + ' · ' + match.winner + ' won', matchPath(match.match_id));
  }
}

async function match() {
  const match = await get('/v1/matches/' + encodeURIComponent(parts[1]));
  section(match.summary.winner + ' won');
  add(root, 'p', date(match.summary.recorded_at), { class: 'muted' });
  add(root, 'h2', 'Bridge Stories');
  if (!match.bridge_story) {
    add(root, 'p', 'Bridge details are unavailable for this match.');
  } else if (!match.bridge_story.length) {
    add(root, 'p', 'The bridge stayed closed.');
  } else {
    const list = add(root, 'ol', null, { class: 'openings' });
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
      for (const event of events) add(article, 'p', clock(event.tick) + ' · ' + event.text);
      if (!opening.crossings.length) add(article, 'p', 'Neither team completed a crossing.', { class: 'muted' });
    }
  }
  add(root, 'h2', 'Score changes');
  const body = table(['Team', 'Player', 'Change']);
  for (const seat of match.seats) {
    const tr = add(body, 'tr');
    add(tr, 'td', seat.team);
    const cell = add(tr, 'td');
    if (seat.player) link(cell, seat.handle, playerPath(seat.player));
    else cell.textContent = 'Unclaimed player';
    const delta = seat.score_after == null ? null : seat.score_after - seat.score_before;
    add(tr, 'td', delta == null ? '—' : (delta > 0 ? '+' : '') + delta);
  }
}

const load = parts[0] === 'players' ? player : parts[0] === 'matches' ? match : standings;
try { await load(); }
catch (error) {
  section(error.message);
  link(root, 'Return to the leaderboard', '/standings');
} finally { root.removeAttribute('aria-busy'); }
