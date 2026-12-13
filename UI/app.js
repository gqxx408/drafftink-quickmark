/* ============================================================
   快阅 · 无框阅卷工作台  —  Vue 3 (global build, 纯离线可运行)
   核心：键盘输入打分 / 双栏阅卷 / 模板自动切区块 / 离线发布
   ============================================================ */
const { createApp, ref, reactive, computed, onMounted, onUnmounted } = Vue;

createApp({
  setup() {
    /* ---------------- 基础数据 ---------------- */
    const exam = { name: '六年级数学期中', subject: '数学' };
    const fullScore = 12;
    const currentQuestion = {
      no: 1,
      title: '如图，正方形边长为 8 cm，求阴影部分面积，并写出计算过程。',
      bbox: '[124, 706, 1580, 486]'
    };

    // 模拟「模板自动配准后切出的主观题作答区」内容
    const sheets = [
      { id: 'S01', no: '20260104', name: '陈知远', klass: '六(3)班', lines: [
        { indent: 0,  text: '解：正方形面积 = 8 × 8 = 64 (cm²)' },
        { indent: 24, text: '圆的半径 = 8 ÷ 2 = 4 (cm)' },
        { indent: 24, text: '圆面积 = 3.14 × 4² = 50.24 (cm²)' },
        { indent: 0,  text: '阴影面积 = 64 − 50.24 = 13.76 (cm²)' },
        { indent: 0,  text: '答：阴影部分面积为 13.76 cm²。' }
      ]},
      { id: 'S02', no: '20260111', name: '林晓', klass: '六(3)班', lines: [
        { indent: 0,  text: '8 × 8 = 64' },
        { indent: 20, text: '3.14 × 4 × 4 = 50.24' },
        { indent: 0,  text: '64 − 50.24 = 13.76 cm²' }
      ]},
      { id: 'S03', no: '20260118', name: '周子墨', klass: '六(3)班', lines: [
        { indent: 0,  text: '正方形面积：8² = 64 cm²' },
        { indent: 24, text: '半径 r = 4 cm' },
        { indent: 24, text: '半圆面积 = 3.14 × 4² ÷ 2 = 25.12' },
        { indent: 0,  text: '64 − 25.12 = 38.88 cm²' }
      ]},
      { id: 'S04', no: '20260125', name: '许一诺', klass: '六(3)班', lines: [
        { indent: 0,  text: '解：S正 = 8 × 8 = 64 (cm²)' },
        { indent: 24, text: 'S圆 = πr² = 3.14 × 4² = 50.24 (cm²)' },
        { indent: 0,  text: 'S阴 = 64 − 50.24 = 13.76 (cm²)' },
        { indent: 0,  text: '答：13.76 平方厘米。单位写清楚。' }
      ]},
      { id: 'S05', no: '20260132', name: '沈亦', klass: '六(3)班', lines: [
        { indent: 0,  text: '64 − 3.14 × 4 × 4' },
        { indent: 0,  text: '= 64 − 50.24 = 13.76' }
      ]},
      { id: 'S06', no: '20260139', name: '顾清和', klass: '六(3)班', lines: [
        { indent: 0,  text: '正方形：8 × 8 = 64' },
        { indent: 24, text: '圆：3.14 × (8÷2)² = 50.24' },
        { indent: 0,  text: '阴影 = 64 − 50.24 = 13.76 cm²' },
        { indent: 0,  text: '答：阴影面积为 13.76 cm²' }
      ]},
      { id: 'S07', no: '20260146', name: '唐可', klass: '六(3)班', lines: [
        { indent: 0,  text: '8 × 8 = 64 cm²' },
        { indent: 20, text: '3.14 × 8² = 200.96  （半径搞错了）' },
        { indent: 0,  text: '64 − 200.96 …' }
      ]},
      { id: 'S08', no: '20260153', name: '陆言', klass: '六(3)班', lines: [
        { indent: 0,  text: 'S正 = 64 cm²，r = 4 cm' },
        { indent: 24, text: 'S圆 = 3.14 × 4² = 50.24 cm²' },
        { indent: 0,  text: 'S阴 = 13.76 cm²，答：13.76 cm²' }
      ]}
    ];

    const pointTexts = [
      '正确求出正方形面积',
      '正确求出半径 / 圆面积',
      '阴影面积计算正确',
      '作答规范（单位、答句）'
    ];
    const points = reactive(pointTexts.map(text => ({ text, val: 3, on: false })));
    const presets = [0, 3, 6, 9, 12];
    const quickComments = ['步骤完整', '注意单位', '半径看错了', '补上答句', '计算有误'];

    const helpRows = [
      { keys: ['0', '~', '9'], d: '直接打分（连按 1、2 = 12 分）' },
      { keys: ['Enter'], d: '提交并跳下一份' },
      { keys: ['J'], d: '跳过 / 下一份' },
      { keys: ['K'], d: '上一份' },
      { keys: ['Backspace'], d: '清空当前输入' },
      { keys: ['+', '-'], d: '±0.5 微调' },
      { keys: ['Space'], d: '直接给满分' },
      { keys: ['Esc'], d: '撤销输入 / 回退上一份' },
      { keys: ['Shift', '1~4'], d: '切换得分点（自动 3 分/点）' },
      { keys: ['?'], d: '打开本速查表' }
    ];

    const blocks = [
      { label: '考号填涂区', type: 'student_id', id: 0, color: '#0ca678',
        coord: 'x .10  y .05  w .30  h .08',
        style: { left: '10%', top: '5%', width: '30%', height: '8%', borderColor: '#0ca678', background: 'rgba(12,166,120,.10)', color: '#0b7a58' } },
      { label: '客观题区 · 20 题 × ABCD', type: 'objective', id: 0, color: '#1c7ed6',
        coord: 'x .10  y .15  w .80  h .30',
        style: { left: '10%', top: '15%', width: '80%', height: '30%', borderColor: '#1c7ed6', background: 'rgba(28,126,214,.09)', color: '#1864ab' } },
      { label: '主观题 1 · 满分 12', type: 'subjective', id: 1, color: '#f08c00',
        coord: 'x .10  y .50  w .80  h .15',
        style: { left: '10%', top: '50%', width: '80%', height: '15%', borderColor: '#f08c00', background: 'rgba(240,140,0,.10)', color: '#a86400' } },
      { label: '主观题 2 · 满分 18', type: 'subjective', id: 2, color: '#e8590c',
        coord: 'x .10  y .70  w .80  h .20',
        style: { left: '10%', top: '70%', width: '80%', height: '20%', borderColor: '#e8590c', background: 'rgba(232,89,12,.09)', color: '#a33a06' } }
    ];

    const uncertain = reactive([
      { no: '04', name: '许一诺', q: 7,  detected: 'B/C', conf: 61, confirmed: '' },
      { no: '17', name: '唐可',   q: 12, detected: '空',  conf: 48, confirmed: '' },
      { no: '25', name: '沈亦',   q: 15, detected: 'A/D', conf: 57, confirmed: '' }
    ]);

    /* ---------------- 状态 ---------------- */
    const view = ref('marking');
    const theme = ref('dark');
    const helpOpen = ref(false);
    const celebrate = ref(false);
    const published = ref(false);
    const cursor = ref(0);
    const score = ref(null);
    const digitBuf = ref('');
    const comment = ref('');
    const toast = ref(null);
    const pulsing = ref(false);
    const invalidFlash = ref(false);
    const clock = ref('');
    const results = reactive({});          // sheetId -> { score, comment, pointState }
    const history = [];                    // 撤销栈
    let bufTimer = null, pulseTimer = null, toastTimer = null, tickTimer = null;

    const navItems = computed(() => [
      { id: 'marking',  label: '阅卷工作台', icon: 'i-mark' },
      { id: 'review',   label: '存疑复核',   icon: 'i-review', badge: uncertainCount.value || '' },
      { id: 'template', label: '模板编辑',   icon: 'i-template' },
      { id: 'stats',    label: '统计面板',   icon: 'i-chart' },
      { id: 'publish',  label: '发布成绩',   icon: 'i-send' }
    ]);

    const current = computed(() => sheets[cursor.value]);
    const doneCount = computed(() => Object.keys(results).length);
    const allDone = computed(() => doneCount.value === sheets.length);
    const uncertainCount = computed(() => uncertain.filter(u => !u.confirmed).length);
    const submitted = computed(() => Object.values(results).map(r => r.score));
    const averageScore = computed(() => {
      if (!submitted.value.length) return '0.0';
      return (submitted.value.reduce((a, b) => a + b, 0) / submitted.value.length).toFixed(1);
    });
    const rate = computed(() => Math.round(Number(averageScore.value) / fullScore * 100));
    const fullCount = computed(() => submitted.value.filter(s => s === fullScore).length);
    const buckets = computed(() => {
      const defs = [
        { label: '0–3',   lo: 0,  hi: 3 },
        { label: '3–6',   lo: 3,  hi: 6 },
        { label: '6–9',   lo: 6,  hi: 9 },
        { label: '9–12',  lo: 9,  hi: 12.01 }
      ];
      const ns = defs.map(d => submitted.value.filter(s => s >= d.lo && s < d.hi).length);
      const max = Math.max(1, ...ns);
      return defs.map((d, i) => ({ label: d.label, n: ns[i], h: Math.max(4, Math.round(ns[i] / max * 120)) }));
    });

    const ringDash = 2 * Math.PI * 16;
    const ringOffset = computed(() => ringDash * (1 - doneCount.value / sheets.length));

    /* ---------------- 工具 ---------------- */
    const fmt = v => Number.isInteger(v) ? String(v) : v.toFixed(1);
    const clamp = v => Math.min(fullScore, Math.max(0, v));

    function showToast(text, type = '') {
      toast.value = { text, type };
      clearTimeout(toastTimer);
      toastTimer = setTimeout(() => { toast.value = null; }, 1900);
    }
    function pulse() {
      pulsing.value = false;
      clearTimeout(pulseTimer);
      requestAnimationFrame(() => {
        pulsing.value = true;
        pulseTimer = setTimeout(() => { pulsing.value = false; }, 190);
      });
    }
    function flashInvalid() {
      invalidFlash.value = false;
      requestAnimationFrame(() => {
        invalidFlash.value = true;
        setTimeout(() => { invalidFlash.value = false; }, 320);
      });
    }

    /* ---------------- 键盘打分核心 ---------------- */
    // 判断当前输入缓冲能否再接一位数字组成合法分数（如 "1" 可接 0/1/2 → 10/11/12）
    function canExtend(buf) {
      for (let d = 0; d <= 9; d++) {
        if (Number(buf + d) <= fullScore) return true;
      }
      return false;
    }
    function appendDigit(d) {
      clearTimeout(bufTimer);
      const candidate = digitBuf.value + d;
      digitBuf.value = Number(candidate) > fullScore ? d : candidate; // 超限则视为重新开始输入
      setScore(Number(digitBuf.value), true);
      bufTimer = setTimeout(() => { digitBuf.value = ''; }, canExtend(digitBuf.value) ? 950 : 650);
    }
    function setScore(v, fromDigit = false) {
      score.value = clamp(v);
      if (!fromDigit) { clearTimeout(bufTimer); digitBuf.value = ''; }
      pulse();
    }
    function nudge(delta) {
      clearTimeout(bufTimer); digitBuf.value = '';
      setScore(clamp((score.value === null ? 0 : score.value) + delta));
    }
    function clearInput() {
      clearTimeout(bufTimer); digitBuf.value = '';
      score.value = null;
      points.forEach(p => { p.on = false; });
      pulse();
    }
    function togglePoint(i) {
      points[i].on = !points[i].on;
      const onCount = points.filter(p => p.on).length;
      clearTimeout(bufTimer); digitBuf.value = '';
      setScore(clamp(onCount * 3));
    }
    function addComment(c) {
      comment.value = comment.value ? (comment.value.includes(c) ? comment.value : comment.value + '；' + c) : c;
    }

    /* ---------------- 试卷流转 ---------------- */
    function loadSheet(i) {
      cursor.value = i;
      const r = results[sheets[i].id];
      score.value = r ? r.score : null;
      comment.value = r ? r.comment : '';
      points.forEach((p, k) => { p.on = r ? r.pointState[k] : false; });
      clearTimeout(bufTimer); digitBuf.value = '';
    }
    function findNextUnmarked(from) {
      for (let k = 1; k <= sheets.length; k++) {
        const i = (from + k) % sheets.length;
        if (!results[sheets[i].id]) return i;
      }
      return null;
    }
    function next() { loadSheet((cursor.value + 1) % sheets.length); }
    function prev() { loadSheet((cursor.value - 1 + sheets.length) % sheets.length); }

    function commit() {
      if (score.value === null) {
        flashInvalid();
        showToast('先按数字键打分，再按 Enter 提交', 'warn');
        return;
      }
      const id = current.value.id;
      const pointState = points.map(p => p.on);
      history.push({ id, index: cursor.value, prev: results[id] ? { ...results[id] } : null });
      results[id] = { score: score.value, comment: comment.value, pointState };
      showToast('已提交 ' + fmt(score.value) + ' 分', '');
      comment.value = '';
      const nxt = findNextUnmarked(cursor.value);
      if (nxt !== null) loadSheet(nxt);
      else { celebrate.value = true; }
    }
    function undo() {
      if (digitBuf.value || score.value !== null) {
        clearInput();
        showToast('已清空当前输入', '');
        return;
      }
      const h = history.pop();
      if (!h) { showToast('没有可撤销的记录', 'warn'); return; }
      if (h.prev) results[h.id] = h.prev; else delete results[h.id];
      loadSheet(h.index);
      showToast('已撤销上一份提交', '');
    }

    /* ---------------- 视图动作 ---------------- */
    function toggleTheme() {
      theme.value = theme.value === 'dark' ? 'light' : 'dark';
      document.documentElement.dataset.theme = theme.value;
    }
    function publish() { published.value = true; }

    /* ---------------- 全局键盘 ---------------- */
    function onKey(e) {
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      const k = e.key;

      if (helpOpen.value) {
        if (k === 'Escape' || k === '?') { helpOpen.value = false; e.preventDefault(); }
        return;
      }
      if (k === '?' || (k === '/' && e.shiftKey)) { helpOpen.value = true; e.preventDefault(); return; }
      if (celebrate.value) { if (k === 'Escape') celebrate.value = false; return; }
      if (view.value !== 'marking') return;
      // 输入框聚焦时不劫持（模板中 @keydown.stop 已拦截，此处为双保险）
      const t = e.target;
      if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.isContentEditable)) {
        if (k === 'Escape') t.blur();
        return;
      }

      if (/^[0-9]$/.test(k))                       { appendDigit(k); e.preventDefault(); }
      else if (k === 'Enter')                      { commit(); e.preventDefault(); }
      else if (k === 'Backspace')                  { clearInput(); e.preventDefault(); }
      else if (k === 'Escape')                     { undo(); e.preventDefault(); }
      else if (k === 'j' || k === 'J' || k === 'ArrowRight') { next(); e.preventDefault(); }
      else if (k === 'k' || k === 'K' || k === 'ArrowLeft')  { prev(); e.preventDefault(); }
      else if (k === '+' || k === '=')             { nudge(0.5); e.preventDefault(); }
      else if (k === '-' || k === '_')             { nudge(-0.5); e.preventDefault(); }
      else if (k === ' ' || e.code === 'Space')    { setScore(fullScore); e.preventDefault(); }
      else if (e.shiftKey && /^Digit[1-4]$/.test(e.code)) {
        togglePoint(Number(e.code.slice(5)) - 1);
        e.preventDefault();
      }
    }

    onMounted(() => {
      window.addEventListener('keydown', onKey);
      const tick = () => { clock.value = new Date().toLocaleTimeString('zh-CN', { hour12: false }); };
      tick();
      tickTimer = setInterval(tick, 1000);
    });
    onUnmounted(() => {
      window.removeEventListener('keydown', onKey);
      [bufTimer, pulseTimer, toastTimer, tickTimer].forEach(clearTimeout);
      clearInterval(tickTimer);
    });

    return {
      exam, fullScore, currentQuestion, sheets, points, presets, quickComments,
      helpRows, blocks, uncertain, navItems,
      view, theme, helpOpen, celebrate, published, cursor, score, digitBuf,
      comment, toast, pulsing, invalidFlash, clock,
      current, doneCount, allDone, uncertainCount, averageScore, rate, fullCount,
      buckets, ringDash, ringOffset,
      fmt, setScore, togglePoint, addComment, commit, undo, next, prev,
      toggleTheme, publish
    };
  }
}).mount('#app');
