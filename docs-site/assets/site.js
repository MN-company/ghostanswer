document.documentElement.classList.add('js');
const $ = (selector, root = document) => root.querySelector(selector);
const $$ = (selector, root = document) => [...root.querySelectorAll(selector)];
const words = document.documentElement.lang === 'it'
  ? {copy: 'Copia', copied: 'Copiato.', selected: 'Testo selezionato: copialo dalla tastiera.', edit: 'Modifica', done: 'Fatto'}
  : {copy: 'Copy', copied: 'Copied.', selected: 'Text selected: copy it with your keyboard.', edit: 'Edit', done: 'Done'};

async function copy(element, status) {
  try {
    await navigator.clipboard.writeText(element.innerText.trim());
    status.textContent = words.copied;
  } catch {
    getSelection().selectAllChildren(element);
    status.textContent = words.selected;
  }
}
for (const button of $$('[data-copy]')) button.addEventListener('click', () => copy(document.getElementById(button.dataset.copy), $('.copy-status', button.parentElement)));

for (const pre of $$('article pre')) {
  const wrap = document.createElement('div'), button = document.createElement('button'), status = document.createElement('span');
  wrap.className = 'code-wrap';
  button.className = 'code-copy';
  button.type = 'button';
  button.textContent = words.copy;
  status.className = 'copy-status';
  status.setAttribute('role', 'status');
  pre.tabIndex = 0;
  pre.before(wrap);
  wrap.append(pre, button, status);
  button.addEventListener('click', () => copy(pre, status));
}

// Opening scene. The three levels are plain radio buttons and CSS; this adds sending and editing the draft.
const hero = $('.hero');
if (hero) {
  const draft = $('[data-draft]'), editor = $('[data-editor]'), edit = $('[data-edit]'), reply = $('[data-reply]'), original = draft.textContent;
  const editing = on => {
    draft.hidden = on;
    editor.hidden = !on;
    edit.textContent = on ? words.done : words.edit;
  };
  const keep = () => { draft.textContent = editor.value.trim() || original; editing(false); };
  const reset = () => { hero.classList.remove('sent'); draft.textContent = reply.textContent = original; editing(false); };
  edit.addEventListener('click', () => {
    if (!editor.hidden) return keep();
    editor.value = draft.textContent;
    editing(true);
    editor.focus();
  });
  $('[data-send]').addEventListener('click', () => {
    if (!editor.hidden) keep();
    reply.textContent = draft.textContent;
    hero.classList.add('sent');
    reply.focus({preventScroll: true});
  });
  $('[data-again]').addEventListener('click', () => { reset(); $('#level-propone').focus(); });
  for (const level of $$('[name=level]')) level.addEventListener('change', reset);
}

const input = $('#tool-filter'), mode = $('#tool-mode');
if (input && mode) {
  const rows = $$('[data-tool]');
  const filter = () => {
    const query = input.value.toLowerCase().trim();
    let count = 0;
    for (const row of rows) {
      const allowed = mode.value === 'all' || row.dataset[mode.value] === 'true';
      row.hidden = !allowed || !row.dataset.tool.includes(query);
      if (!row.hidden) count++;
    }
    $('#tool-count').textContent = count + (count === 1 ? ' tool' : ' tools');
    $('#tool-empty').hidden = count !== 0;
  };
  const clear = () => { input.value = ''; mode.value = 'all'; filter(); };
  const openTarget = () => {
    const row = document.getElementById(location.hash.slice(1));
    if (!row?.matches('.tool-row')) return;
    clear();
    row.open = true;
    row.scrollIntoView({block: 'start'});
  };
  input.addEventListener('input', filter);
  mode.addEventListener('change', filter);
  $('#tool-clear').addEventListener('click', () => { clear(); input.focus(); });
  addEventListener('hashchange', openTarget);
  openTarget();
}

const docsNav = $('.docs-disclosure');
if (docsNav) {
  const wide = matchMedia('(min-width:861px)'), sync = () => { docsNav.open = wide.matches; };
  sync();
  wide.addEventListener('change', sync);
}
