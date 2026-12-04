<script lang="ts">
  // 底部终端区：每台设备一个 xterm 标签，行编辑（历史/补全/?帮助/Ctrl+C）。
  import { onMount } from 'svelte';
  import { Terminal } from '@xterm/xterm';
  import { FitAddon } from '@xterm/addon-fit';
  import '@xterm/xterm/css/xterm.css';
  import { getSim, execCommandResult, promptOf, completeOf, dumpSummary } from '../lib/sim';
  import { app, deviceName, closeTerminal, refreshFrom } from '../lib/store.svelte';
  import { markDirty } from '../lib/persistence';
  import { theme } from '../lib/theme.svelte';
  import { t } from '../lib/i18n.svelte';

  interface Editor {
    term: Terminal;
    fit: FitAddon;
    buffer: string;
    /** 光标在 buffer 中的下标（0..=buffer.length），支持行内编辑 */
    cursor: number;
    /** 当前已绘制在屏幕上的输入长度（保持与 buffer.length 一致） */
    drawn: number;
    /** 当前提示符文本及其显示宽度（CJK 宽字符按 2 列计） */
    prompt: string;
    promptW: number;
    history: string[];
    histIdx: number;
    dev: number;
  }

  // 面板高度可上下拖动：向上拖增高 CLI 区域（画布相应缩小），双击/ Home 恢复默认。
  const MIN_H = 120;
  const DEFAULT_H = 260;
  const HEIGHT_KEY = 'netemu.termHeight.v1';
  let panelH = $state(DEFAULT_H);
  let dragY = 0;
  let dragH = 0;

  function clampH(h: number) {
    const max = Math.max(MIN_H, Math.round(window.innerHeight * 0.8));
    return Math.min(max, Math.max(MIN_H, h));
  }
  function persistH() {
    try {
      localStorage.setItem(HEIGHT_KEY, String(panelH));
    } catch {
      /* 隐私模式等场景忽略 */
    }
  }
  function onResizeDown(e: PointerEvent) {
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    dragY = e.clientY;
    dragH = panelH;
    document.body.classList.add('term-resizing');
  }
  function onResizeMove(e: PointerEvent) {
    if (!(e.buttons & 1)) return;
    panelH = clampH(dragH + (dragY - e.clientY));
  }
  function onResizeUp(e: PointerEvent) {
    const el = e.currentTarget as HTMLElement;
    if (el.hasPointerCapture(e.pointerId)) el.releasePointerCapture(e.pointerId);
    document.body.classList.remove('term-resizing');
    persistH();
  }
  function resetHeight() {
    panelH = DEFAULT_H;
    persistH();
  }
  function onResizeKey(e: KeyboardEvent) {
    const step = 24;
    if (e.key === 'ArrowUp') panelH = clampH(panelH + step);
    else if (e.key === 'ArrowDown') panelH = clampH(panelH - step);
    else if (e.key === 'Home') panelH = DEFAULT_H;
    else return;
    e.preventDefault();
    persistH();
  }

  const editors = new Map<number, Editor>();
  let bodyEl: HTMLDivElement | undefined = $state();

  // 终端配色随主题：暗「机房夜航」/ 亮「打印纸」
  const TERM_THEMES = {
    dark: {
      background: '#0b1020',
      foreground: '#dbe4ff',
      cursor: '#38bdf8',
      selectionBackground: '#264f78',
      black: '#0b1020',
      red: '#f87171',
      green: '#34d399',
      yellow: '#fbbf24',
      blue: '#60a5fa',
      magenta: '#c084fc',
      cyan: '#38bdf8',
      white: '#dbe4ff',
    },
    light: {
      background: '#f7f6f2',
      foreground: '#33322e',
      cursor: '#1e5fbf',
      selectionBackground: '#cddcf5',
      black: '#3a3730',
      red: '#c0392b',
      green: '#2f7d46',
      yellow: '#a16207',
      blue: '#1d4ed8',
      magenta: '#a21caf',
      cyan: '#0e7490',
      white: '#57534a',
    },
  } as const;

  function refreshSim() {
    const s = dumpSummary(getSim());
    refreshFrom(s.devices, s.links);
    markDirty();
  }

  /** 提示符显示宽度（CJK 宽字符按 2 列计）。 */
  function displayWidth(s: string): number {
    let w = 0;
    for (const ch of s) {
      const cp = ch.codePointAt(0) ?? 0;
      const wide =
        (cp >= 0x1100 && cp <= 0x115f) ||
        (cp >= 0x2e80 && cp <= 0xa4cf) ||
        (cp >= 0xac00 && cp <= 0xd7a3) ||
        (cp >= 0xf900 && cp <= 0xfaff) ||
        (cp >= 0xfe30 && cp <= 0xfe6f) ||
        (cp >= 0xff00 && cp <= 0xff60) ||
        (cp >= 0xffe0 && cp <= 0xffe6) ||
        (cp >= 0x1f300 && cp <= 0x1faff);
      w += wide ? 2 : 1;
    }
    return w;
  }

  /** 光标前有 pos 个显示列时，光标在输入区内的屏幕行/列。 */
  function cellAt(pos: number, cols: number): { row: number; col: number } {
    if (pos <= 0) return { row: 0, col: 0 };
    if (pos % cols === 0) return { row: pos / cols - 1, col: cols - 1 };
    return { row: Math.floor(pos / cols), col: pos % cols };
  }

  function setPrompt(ed: Editor, p: string) {
    ed.prompt = p;
    ed.promptW = displayWidth(p);
  }

  function writePrompt(ed: Editor) {
    const p = promptOf(getSim(), ed.dev);
    ed.term.write('\r\n' + p);
    setPrompt(ed, p);
    ed.buffer = '';
    ed.cursor = 0;
    ed.drawn = 0;
  }

  /** 从当前屏幕光标回到输入区首行行首（只移动，不擦除）。
   *  用相对上移而非读取 `buffer.active.cursorY`：写入是排队执行的，相对移动在
   *  所有先前写入之后才生效，因此不会因异步渲染读到过期的光标行。 */
  function goToInputStart(ed: Editor, cols: number) {
    const rowsAbove = cellAt(ed.promptW + ed.cursor, cols).row;
    ed.term.write('\r');
    if (rowsAbove > 0) ed.term.write(`\x1b[${rowsAbove}A`);
  }

  /** 在已擦除的输入区重写 prompt+buffer，并按逻辑光标定位。 */
  function paint(ed: Editor) {
    const cols = ed.term.cols || 80;
    ed.term.write(ed.prompt + ed.buffer);
    ed.drawn = ed.buffer.length;
    const end = cellAt(ed.promptW + ed.buffer.length, cols);
    const target = cellAt(ed.promptW + ed.cursor, cols);
    const up = end.row - target.row;
    if (up > 0) ed.term.write(`\x1b[${up}A`);
    ed.term.write('\r');
    if (target.col > 0) ed.term.write(`\x1b[${target.col}C`);
  }

  /**
   * 行中编辑的统一重绘入口：按**旧**逻辑光标回到输入区首行，擦除到屏幕末尾，
   * 再整体重写 `prompt + buffer`。不再依赖 `\b \b`、`\x1b[C/D` 跨折行边界。
   */
  function redrawTo(ed: Editor, newBuffer: string, newCursor: number) {
    const cols = ed.term.cols || 80;
    goToInputStart(ed, cols);
    ed.buffer = newBuffer;
    ed.cursor = newCursor;
    ed.term.write('\x1b[J');
    paint(ed);
  }

  /** 另起一行重写 `prompt + buffer`（帮助 / 补全输出之后用）。 */
  function freshLine(ed: Editor) {
    const p = promptOf(getSim(), ed.dev);
    ed.term.write('\r\n' + p + ed.buffer);
    setPrompt(ed, p);
    ed.drawn = ed.buffer.length;
    const cols = ed.term.cols || 80;
    const end = cellAt(ed.promptW + ed.buffer.length, cols);
    const target = cellAt(ed.promptW + ed.cursor, cols);
    const up = end.row - target.row;
    if (up > 0) ed.term.write(`\x1b[${up}A`);
    ed.term.write('\r');
    if (target.col > 0) ed.term.write(`\x1b[${target.col}C`);
  }

  function rewrite(ed: Editor, text: string) {
    redrawTo(ed, text, text.length);
  }

  /**
   * 在光标处插入一个字符（行尾时走快路径，不整行重绘）。
   * 例外：行尾恰好落在整行边界（提示符 + 缓冲区长度是 cols 的整数倍）时必须整体重绘。
   * 光标经 paint / freshLine / End 定位到边界后，停在最后一个已显示字符所在的单元格上
   * （不是待换行状态），此时直接写字符会把它覆盖掉，屏幕比缓冲区少一个字符。
   */
  function insertAt(ed: Editor, ch: string) {
    const cols = ed.term.cols || 80;
    const atWrapEdge = (ed.promptW + ed.cursor) % cols === 0;
    if (ed.cursor === ed.buffer.length && !atWrapEdge) {
      ed.buffer += ch;
      ed.cursor += 1;
      ed.drawn = ed.buffer.length;
      ed.term.write(ch);
      return;
    }
    redrawTo(
      ed,
      ed.buffer.slice(0, ed.cursor) + ch + ed.buffer.slice(ed.cursor),
      ed.cursor + 1,
    );
  }

  function moveCursor(ed: Editor, delta: number) {
    const next = Math.min(ed.buffer.length, Math.max(0, ed.cursor + delta));
    if (next === ed.cursor) return;
    const cols = ed.term.cols || 80;
    const from = cellAt(ed.promptW + ed.cursor, cols);
    const to = cellAt(ed.promptW + next, cols);
    ed.cursor = next;
    if (from.row > to.row) {
      ed.term.write('\r' + `\x1b[${from.row - to.row}A` + (to.col > 0 ? `\x1b[${to.col}C` : ''));
    } else if (from.row < to.row) {
      ed.term.write('\r' + `\x1b[${to.row - from.row}B` + (to.col > 0 ? `\x1b[${to.col}C` : ''));
    } else if (to.col > from.col) {
      ed.term.write(`\x1b[${to.col - from.col}C`);
    } else if (to.col < from.col) {
      ed.term.write(`\x1b[${from.col - to.col}D`);
    }
  }

  async function submit(ed: Editor) {
    const line = ed.buffer;
    ed.term.write('\r\n');
    ed.buffer = '';
    ed.cursor = 0;
    ed.drawn = 0;
    if (line.trim()) {
      ed.history.push(line);
      if (ed.history.length > 200) ed.history.shift();
    }
    ed.histIdx = ed.history.length;
    if (line.trim()) {
      const r = execCommandResult(getSim(), ed.dev, line);
      // 设备文本与模拟器提示各自只渲染一次，不伪造厂商报错、不双写。
      if (r.deviceOutput) ed.term.write(r.deviceOutput + '\r\n');
      for (const n of r.simulatorNotices) {
        ed.term.write('\x1b[90m' + n + '\x1b[0m\r\n');
      }
      refreshSim();
    }
    const p = promptOf(getSim(), ed.dev);
    ed.term.write(p);
    setPrompt(ed, p);
  }

  function handleData(ed: Editor, data: string) {
    // 粘贴多字符
    if (data.length > 1 && !data.startsWith('\x1b')) {
      for (const ch of data) {
        if (ch === '\r') {
          void submit(ed);
          return;
        }
        handleChar(ed, ch);
      }
      return;
    }
    handleChar(ed, data);
  }

  function handleChar(ed: Editor, ch: string) {
    switch (ch) {
      case '\r': {
        void submit(ed);
        return;
      }
      case '\x7f': {
        if (ed.cursor > 0) {
          redrawTo(
            ed,
            ed.buffer.slice(0, ed.cursor - 1) + ed.buffer.slice(ed.cursor),
            ed.cursor - 1,
          );
        }
        return;
      }
      case '\x03': {
        ed.term.write('^C');
        writePrompt(ed);
        return;
      }
      case '\t': {
        const r = completeOf(getSim(), ed.dev, ed.buffer);
        if (r.line !== ed.buffer) {
          rewrite(ed, r.line);
        } else if (r.options.length) {
          ed.term.write('\r\n' + r.options.join('   '));
          freshLine(ed);
        }
        return;
      }
      case '?': {
        // `?` 只是临时查询：按「光标之前的内容 + ?」请求帮助，`?` 不写入编辑缓冲区。
        // 视觉上把 `?` 插到光标处（整行重绘，避免覆盖光标处字符），帮助渲染完再按原样
        // 恢复输入（含尾随空格）与原光标位置，不 trimEnd、不提交、不记历史。
        const originalBuffer = ed.buffer;
        const originalCursor = ed.cursor;
        const out = execCommandResult(
          getSim(),
          ed.dev,
          originalBuffer.slice(0, originalCursor) + '?',
        ).deviceOutput;
        const withQuestion =
          originalBuffer.slice(0, originalCursor) + '?' + originalBuffer.slice(originalCursor);
        redrawTo(ed, withQuestion, withQuestion.length);
        if (out) ed.term.write('\r\n' + out);
        ed.buffer = originalBuffer;
        ed.cursor = originalCursor;
        freshLine(ed);
        return;
      }
      case '\x1b[A': {
        // 上
        if (ed.histIdx > 0) {
          ed.histIdx -= 1;
          rewrite(ed, ed.history[ed.histIdx] ?? '');
        }
        return;
      }
      case '\x1b[D':
      case '\x1bOD': {
        // 左：光标左移一格，不改变输入
        moveCursor(ed, -1);
        return;
      }
      case '\x1b[C':
      case '\x1bOC': {
        // 右
        moveCursor(ed, 1);
        return;
      }
      case '\x1b[H':
      case '\x1bOH':
      case '\x01': {
        // Home / Ctrl+A
        moveCursor(ed, -ed.cursor);
        return;
      }
      case '\x1b[F':
      case '\x1bOF':
      case '\x05': {
        // End / Ctrl+E
        moveCursor(ed, ed.buffer.length - ed.cursor);
        return;
      }
      case '\x1b[3~': {
        // Delete：删除光标处字符
        if (ed.cursor < ed.buffer.length) {
          redrawTo(
            ed,
            ed.buffer.slice(0, ed.cursor) + ed.buffer.slice(ed.cursor + 1),
            ed.cursor,
          );
        }
        return;
      }
      case '\x1b[B': {
        // 下
        if (ed.histIdx < ed.history.length) {
          ed.histIdx += 1;
          rewrite(ed, ed.history[ed.histIdx] ?? '');
        }
        return;
      }
      default: {
        if (ch.startsWith('\x1b')) return; // 其余控制序列忽略
        if (ch >= ' ') {
          insertAt(ed, ch);
        }
      }
    }
  }

  function mountEditor(container: HTMLDivElement, dev: number): Editor {
    const term = new Terminal({
      fontSize: 13,
      fontFamily: "'Maple Mono', Consolas, 'Cascadia Mono', monospace",
      theme: TERM_THEMES[theme.name],
      cursorBlink: true,
      scrollback: 5000,
      convertEol: true,    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(container);
    term.onData((data) => {
      const ed = editors.get(dev);
      if (ed) handleData(ed, data);
    });
    term.write(t('term.welcome'));
    const ed: Editor = {
      term,
      fit,
      buffer: '',
      cursor: 0,
      drawn: 0,
      prompt: '',
      promptW: 0,
      history: [],
      histIdx: 0,
      dev,
    };
    setPrompt(ed, promptOf(getSim(), dev));
    term.write(ed.prompt);
    return ed;
  }

  $effect(() => {
    // 为每个打开的 tab 挂载终端
    const open = new Set(app.tabs);
    for (const dev of app.tabs) {
      if (!editors.has(dev) && bodyEl) {
        const holder = document.createElement('div');
        holder.className = 'term-holder';
        holder.dataset.dev = String(dev);
        bodyEl.appendChild(holder);
        const ed = mountEditor(holder, dev);
        editors.set(dev, ed);
        queueMicrotask(() => ed.fit.fit());
      }
    }
    // 清理已关闭/已删除的 tab
    for (const [dev, ed] of editors) {
      if (!open.has(dev)) {
        ed.term.dispose();
        ed.term.element?.remove();
        editors.delete(dev);
      }
    }
    // 显示/隐藏
    for (const [dev, ed] of editors) {
      const holder = ed.term.element?.parentElement;
      if (holder) holder.style.display = dev === app.activeTab ? 'block' : 'none';
      if (dev === app.activeTab) queueMicrotask(() => ed.fit.fit());
    }
  });

  $effect(() => {
    // 跟随主题切换已打开终端的配色
    const t = TERM_THEMES[theme.name];
    for (const ed of editors.values()) {
      ed.term.options.theme = t;
    }
  });

  onMount(() => {
    // 恢复上次拖动的高度（越界值按当前视口收敛）
    const saved = Number(localStorage.getItem(HEIGHT_KEY));
    if (Number.isFinite(saved) && saved >= MIN_H) panelH = clampH(saved);
    const ro = new ResizeObserver(() => {
      for (const ed of editors.values()) {
        if (ed.dev === app.activeTab) ed.fit.fit();
      }
    });
    if (bodyEl) ro.observe(bodyEl);
    return () => ro.disconnect();
  });
</script>

<div class="terminal-panel" style={`height:${panelH}px`}>
  <div
    class="resizer"
    role="slider"
    aria-orientation="vertical"
    aria-label={t('term.resize')}
    aria-valuemin={MIN_H}
    aria-valuemax={Math.round(typeof window === 'undefined' ? DEFAULT_H : window.innerHeight * 0.8)}
    aria-valuenow={Math.round(panelH)}
    title={t('term.resize')}
    tabindex="0"
    onpointerdown={onResizeDown}
    onpointermove={onResizeMove}
    onpointerup={onResizeUp}
    onpointercancel={onResizeUp}
    ondblclick={resetHeight}
    onkeydown={onResizeKey}
  ></div>
  <div class="tabbar">
    {#each app.tabs as dev (dev)}
      <button
        class="tab"
        class:active={dev === app.activeTab}
        onclick={() => (app.activeTab = dev)}
      >
        {deviceName(dev)}
        <span class="x" role="button" tabindex="-1" onclick={(e) => { e.stopPropagation(); closeTerminal(dev); }}>×</span>
      </button>
    {/each}
  </div>
  <div class="term-body" bind:this={bodyEl}></div>
  {#if !app.tabs.length}
    <div class="term-empty">{t('term.empty')}</div>
  {/if}
</div>

<style>
  .terminal-panel {
    position: relative;
    display: flex;
    flex-direction: column;
    min-height: 0;
    border-top: 1px solid var(--border);
    background: var(--bg-panel-2);
  }
  /* 上边缘拖动条：命中区比视觉线宽，避免拖不上 */
  .resizer {
    position: absolute;
    top: -5px;
    left: 0;
    right: 0;
    height: 11px;
    cursor: row-resize;
    touch-action: none;
    z-index: 6;
  }
  .resizer::after {
    content: '';
    position: absolute;
    left: 0;
    right: 0;
    top: 5px;
    height: 1px;
    background: transparent;
    transition: background 0.12s;
  }
  .resizer:hover::after,
  .resizer:focus-visible::after {
    background: var(--accent);
  }
  .resizer:focus-visible {
    outline: none;
  }
  :global(body.term-resizing) {
    cursor: row-resize;
    user-select: none;
  }
  .tabbar {
    display: flex;
    gap: 4px;
    padding: 4px 8px 0;
    align-items: center;
    min-height: 32px;
    border-bottom: 1px solid var(--border);
  }
  .tab {
    border-radius: 6px 6px 0 0;
    border-bottom: none;
    padding: 4px 10px;
  }
  .tab.active {
    background: var(--bg);
    border-color: var(--accent);
    color: var(--accent);
  }
  .tab .x {
    margin-left: 6px;
    opacity: 0.6;
  }
  .tab .x:hover {
    opacity: 1;
    color: var(--bad);
  }
  /* 空态：提示居中，留白是有意的 */
  .term-empty {
    position: absolute;
    inset: 32px 0 0;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-dim);
    font-size: 13px;
    pointer-events: none;
  }
  .term-body {
    flex: 1;
    position: relative;
  }
  :global(.term-holder) {
    position: absolute;
    inset: 0;
    padding: 4px 8px;
  }
</style>
