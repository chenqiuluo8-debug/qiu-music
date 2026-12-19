/* qiu music 前端逻辑 */
(function () {
  'use strict'

  // 第一时间告诉桌面端后端：前端页面已真正加载并运行（桌面端看门狗据此识别 WebView2 白屏）
  try { fetch('/api/client-ready', { keepalive: true }).catch(() => {}) } catch (e) { /* 忽略 */ }

  const $ = (id) => document.getElementById(id)
  const feed = $('feed')
  const audio = $('audio')

  const HEART_PATH = 'M12 21s-7.5-4.6-9.6-9C.8 8.3 2.6 4.5 6.2 4.5c2 0 3.4 1 4.3 2.3l1.5 2 1.5-2c.9-1.3 2.3-2.3 4.3-2.3 3.6 0 5.4 3.8 3.8 7.5C19.5 16.4 12 21 12 21z'
  const SETTINGS_KEY = 'melody.settings.v1'
  const GLASS_STYLES = ['blur', 'acrylic', 'ios', 'liquid']
  const GLASS_LABELS = { blur: '模糊', acrylic: '亚克力', ios: 'iOS 透光玻璃', liquid: '液态玻璃' }
  const DESKTOP_GLASS_STYLES = ['clear', 'blur', 'acrylic', 'ios', 'liquid']
  const DESKTOP_GLASS_LABELS = { clear: '透明', blur: '模糊', acrylic: '亚克力', ios: '透光玻璃', liquid: '液态玻璃' }
  const DEFAULT_SETTINGS = {
    outDevice: '__default__',
    volume: 1,
    quality: '320k',
    desktopLyrics: false,
    desktopSize: 30,
    desktopColor: '#ffffff',
    desktopOpacity: 100,
    desktopFont: '',
    desktopFontName: '',
    desktopGlass: 'liquid',
    desktopLock: false,
    lyricOffset: 0,
    glassBlur: 28,
    glassClear: 72,
    appearanceV: 2,
    ambient: true,
    accent: '#0a84ff',
    glassStyle: 'liquid',
    lyricsGlass: 'liquid',
    orientation: 'portrait',
    favMode: 'order',
    plMode: 'order'
  }
  const LIKED_SOURCE = 'liked'
  const SEARCH_SOURCES = ['all', 'wy', 'tx', 'kw', 'kg', 'mg']
  const SOURCE_LABELS = {
    netease: '网易云', tencent: 'QQ音乐', kuwo: '酷我', kugou: '酷狗', migu: '咪咕',
    wy: '网易云', tx: 'QQ音乐', kw: '酷我', kg: '酷狗', mg: '咪咕'
  }
  const PL_MODES = ['order', 'shuffle', 'one']
  const PL_MODE_LABELS = { order: '顺序', shuffle: '随机', one: '单曲循环' }
  const DEFAULT_MONET = { base: '#0a0c18', mid: '#121a2c', accent: '#2a4a8a' }

  function normHex(v, fallback) {
    return /^#[0-9a-f]{6}$/i.test(String(v || '')) ? String(v).toLowerCase() : fallback
  }

  function normalizeSettings(raw) {
    const s = raw && typeof raw === 'object' ? raw : {}
    const merged = Object.assign({}, DEFAULT_SETTINGS, s)
    // 旧版设置（appearanceV < 2）：外观一次性升级到液态玻璃 + 苹果蓝 + 默认模糊，其余功能设置保留
    if (s.appearanceV !== 2) {
      merged.glassStyle = 'liquid'
      merged.accent = '#0a84ff'
      merged.glassClear = 72
      merged.glassBlur = 28
      merged.ambient = true
      merged.appearanceV = 2
    }
    merged.volume = Math.max(0, Math.min(1, Number(merged.volume)))
    merged.desktopSize = Math.max(18, Math.min(52, Number(merged.desktopSize) || 30))
    merged.desktopOpacity = Math.max(30, Math.min(100, Number(merged.desktopOpacity) || 100))
    merged.desktopColor = normHex(merged.desktopColor, '#ffffff')
    merged.desktopFont = typeof merged.desktopFont === 'string' && /^[a-zA-Z0-9_-]{1,40}$/.test(merged.desktopFont) ? merged.desktopFont : ''
    merged.desktopFontName = typeof merged.desktopFontName === 'string' ? merged.desktopFontName.slice(0, 40) : ''
    merged.glassBlur = Math.max(8, Math.min(48, Number(merged.glassBlur) || 28))
    merged.glassClear = Math.max(30, Math.min(100, Number(merged.glassClear) || 72))
    merged.lyricOffset = Math.max(-1, Math.min(1, Number(merged.lyricOffset) || 0))
    if (!['128k', '320k', 'flac', 'flac24bit'].includes(merged.quality)) merged.quality = '320k'
    if (merged.favMode !== 'shuffle') merged.favMode = 'order'
    if (!PL_MODES.includes(merged.plMode)) merged.plMode = 'order'
    if (merged.orientation !== 'landscape') merged.orientation = 'portrait'
    merged.accent = normHex(merged.accent, '#0a84ff')
    if (!GLASS_STYLES.includes(merged.glassStyle)) merged.glassStyle = 'liquid'
    if (!GLASS_STYLES.includes(merged.lyricsGlass)) merged.lyricsGlass = 'liquid'
    if (!DESKTOP_GLASS_STYLES.includes(merged.desktopGlass)) merged.desktopGlass = 'liquid'
    merged.outDevice = typeof merged.outDevice === 'string' && merged.outDevice ? merged.outDevice : '__default__'
    return merged
  }

  function loadSettings() {
    try {
      const s = JSON.parse(localStorage.getItem(SETTINGS_KEY) || '{}') || {}
      return normalizeSettings(s)
    } catch (e) {
      return normalizeSettings({})
    }
  }

  const state = {
    items: [],
    currentIndex: -1,
    loading: false,
    rendered: 0,
    favorites: new Map(), // id -> { track, saved_at }
    disliked: new Set(),
    preloaded: new Set(),
    view: 'feed',
    nowPlaying: null, // { track, url }
    lyrics: { trackId: null, lines: [], index: -1, loading: false, error: '' },
    lyricsOpen: false,
    desktopOpen: false,
    desktopAvailable: false,
    desktopHoldUntil: 0,
    settings: loadSettings(),
    settingsDirty: false,
    lyricsFonts: [],
    lyricsFontsLoaded: false,
    userScrollUntil: 0,
    lastDesktopPush: 0,
    seeking: false,
    miniSeeking: false,
    suppressToggleUntil: 0,
    feedLoading: true, // 初始加载动画可见（由 JS 泵驱动旋转）
    spinDisc: null, // 当前旋转中的唱片元素
    discAngle: 0, // 唱片累计角度（暂停后保留）
    lastSpinAt: 0,
    // 收藏 / 歌单等列表的播放队列：顺序或随机自动连播
    queue: { kind: '', tracks: [], order: [], pos: -1, mode: 'order' },
    // 定向音频输出（默认设备时走 WebAudio -> WebSocket -> Rust/cpal）
    route: { ctx: null, source: null, processor: null, ws: null, mode: 'default', device: null },
    // 当前歌曲的收听行为（用于按收听时长/完成度/划过次数优化推荐）
    listen: null
  }

  // 设置持久化：本地存储（即时） + 后端 %APPDATA%\\Melody\\settings.json（防抖写入，退出/隐藏页面时立即落盘）
  let settingsSaveTimer = 0
  let lastLyricsStyleBody = ''

  function postSettings(body, beacon) {
    try {
      if (beacon && navigator.sendBeacon) {
        if (navigator.sendBeacon('/api/settings', new Blob([body], { type: 'application/json' }))) return
      }
    } catch (e) { /* 忽略 */ }
    try {
      fetch('/api/settings', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: body,
        keepalive: true
      }).catch(() => {})
    } catch (e) { /* 忽略 */ }
  }

  function flushSettingsNow(beacon) {
    clearTimeout(settingsSaveTimer)
    settingsSaveTimer = 0
    if (!state.settingsDirty) return
    state.settingsDirty = false
    postSettings(JSON.stringify(state.settings), !!beacon)
  }

  function saveSettings() {
    try { localStorage.setItem(SETTINGS_KEY, JSON.stringify(state.settings)) } catch (e) { /* 忽略 */ }
    state.settingsDirty = true
    if (!settingsSaveTimer) settingsSaveTimer = setTimeout(() => flushSettingsNow(false), 180)
  }

  // 启动时以后端 settings.json 为准恢复全部设置（修复仅靠 localStorage、关闭后设置丢失的问题）
  async function hydrateSettings() {
    let remote = null
    try {
      const res = await fetch('/api/settings')
      const d = await res.json()
      if (d && d.ok && d.settings && typeof d.settings === 'object' && Object.keys(d.settings).length) remote = d.settings
    } catch (e) { /* 无后端时退回本地存储 */ }
    if (remote) {
      const merged = normalizeSettings(remote)
      state.settings = merged
      try { localStorage.setItem(SETTINGS_KEY, JSON.stringify(merged)) } catch (e) { /* 忽略 */ }
      state.settingsDirty = true
    } else {
      state.settingsDirty = true // 首次运行：把本地存储中的设置写入后端文件
    }
  }

  // 桌面歌词样式（颜色/透明度/字体/材质）同步给歌词悬浮窗
  function lyricsStylePayload() {
    const s = state.settings
    return {
      color: normHex(s.desktopColor, '#ffffff'),
      opacity: Math.max(30, Math.min(100, Number(s.desktopOpacity) || 100)),
      glass: DESKTOP_GLASS_STYLES.includes(s.desktopGlass) ? s.desktopGlass : 'liquid',
      clear: Math.max(30, Math.min(100, Number(s.glassClear) || 72)),
      fontId: s.desktopFont || '',
      fontName: s.desktopFontName || '',
      accent: normHex(s.accent, '#0a84ff'),
      size: Math.max(18, Math.min(52, Number(s.desktopSize) || 30))
    }
  }

  let lyricsStyleTimer = 0
  function pushLyricsStyle(now) {
    const body = JSON.stringify(lyricsStylePayload())
    if (body === lastLyricsStyleBody && !now) return
    clearTimeout(lyricsStyleTimer)
    const send = () => {
      lyricsStyleTimer = 0
      lastLyricsStyleBody = body
      try {
        fetch('/api/lyrics-style', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: body,
          keepalive: true
        }).catch(() => {})
      } catch (e) { /* 忽略 */ }
    }
    if (now) send()
    else lyricsStyleTimer = setTimeout(send, 90)
  }

  // ========================================================================
  // 横竖屏切换（按钮在卡片右侧上方，状态写入 settings.json，重启后保持）
  // ========================================================================
  function tauriInvoke(cmd, args) {
    try {
      const T = window.__TAURI__ && window.__TAURI__.core
      if (T && typeof T.invoke === 'function') return T.invoke(cmd, args || {})
    } catch (e) { /* 忽略 */ }
    return null
  }

  function applyOrientation(resizeWindow) {
    const landscape = state.settings.orientation === 'landscape'
    const app = $('app')
    if (app) app.classList.toggle('landscape', landscape)
    const btn = $('orientBtn')
    if (btn) {
      const label = landscape ? '切换竖屏' : '切换横屏'
      btn.title = label
      btn.setAttribute('aria-label', label)
      btn.classList.toggle('landscape', landscape)
    }
    if (resizeWindow) {
      const p = tauriInvoke('set_app_orientation', { landscape: landscape })
      if (p && p.catch) p.catch(() => {})
    }
  }

  function toggleOrientation() {
    state.settings.orientation = state.settings.orientation === 'landscape' ? 'portrait' : 'landscape'
    saveSettings()
    flushSettingsNow(false)
    applyOrientation(true)
    toast(state.settings.orientation === 'landscape' ? '已切换为横屏（下次启动保持横屏）' : '已切换为竖屏（下次启动保持竖屏）')
    if (state.lyricsOpen) ensurePump()
  }

  // ========================================================================
  // 莫奈取色：从歌曲封面提取主色 / 中间色 / 强调色（色彩柔和协调），
  // 用作清晰封面背景的兜底与整体色调；封面加载成功后优先显示高分辨率封面。
  // ========================================================================
  const monetCache = new Map()

  function extractMonet(img) {
    try {
      const S = 24
      const c = document.createElement('canvas')
      c.width = S
      c.height = S
      const ctx = c.getContext('2d', { willReadFrequently: true })
      if (!ctx) return null
      ctx.drawImage(img, 0, 0, S, S)
      const data = ctx.getImageData(0, 0, S, S).data
      let sr = 0, sg = 0, sb = 0, sw = 0
      let ar = 0, ag = 0, ab = 0, aw = 0
      for (let i = 0; i < data.length; i += 4) {
        if (data[i + 3] < 128) continue
        const r = data[i], g = data[i + 1], b = data[i + 2]
        const lum = (r + g + b) / 3
        if (lum < 16 || lum > 244) continue
        const mx = Math.max(r, g, b), mn = Math.min(r, g, b)
        const sat = (mx - mn) / 255
        const w = 0.35 + sat * 1.5
        sr += r * w; sg += g * w; sb += b * w; sw += w
        if (sat > 0.22) { ar += r * sat; ag += g * sat; ab += b * sat; aw += sat }
      }
      if (sw <= 0) return null
      const avg = rgbToHsl(sr / sw, sg / sw, sb / sw)
      const dom = aw > 0 ? rgbToHsl(ar / aw, ag / aw, ab / aw) : avg
      // 莫奈风格：低饱和基底 + 柔和主色，整体协调不刺眼
      const base = hslToHex(avg[0], Math.min(58, Math.max(20, avg[1] * 0.62 + 12)), 13)
      const mid = hslToHex((avg[0] * 0.7 + dom[0] * 0.3), Math.min(68, Math.max(26, avg[1] * 0.78 + 10)), 24)
      const accent = hslToHex(dom[0], Math.max(42, Math.min(88, dom[1] * 1.05 + 6)), Math.max(46, Math.min(64, dom[2])))
      return { base: base, mid: mid, accent: accent }
    } catch (e) {
      return null
    }
  }

  function monetPalette(track) {
    const key = track.source + '|' + track.id
    let ent = monetCache.get(key)
    if (!ent) {
      ent = new Promise((resolve) => {
        const img = new Image()
        img.decoding = 'async'
        img.onload = () => resolve(extractMonet(img) || DEFAULT_MONET)
        img.onerror = () => resolve(DEFAULT_MONET)
        img.src = picUrl(track, 96)
      })
      monetCache.set(key, ent)
      if (monetCache.size > 300) {
        const first = monetCache.keys().next().value
        monetCache.delete(first)
      }
    }
    return ent
  }

  function applyMonet(el, track) {
    if (!el || !track) return
    monetPalette(track).then((p) => {
      if (!p) return
      el.style.setProperty('--monet-1', p.base)
      el.style.setProperty('--monet-2', p.mid)
      el.style.setProperty('--monet-3', p.accent)
    })
  }

  // 加载高分辨率封面作为背景（预加载完成后再替换，避免看到半张图/低清图）
  function loadPhotoVar(el, prop, track, size) {
    if (!el || !track) return
    const url = picUrl(track, size || 1000)
    const img = new Image()
    img.decoding = 'async'
    img.onload = () => {
      try { el.style.setProperty(prop, 'url("' + url + '")') } catch (e) { /* 忽略 */ }
    }
    img.src = url
  }

  function toast(msg) {
    const t = $('toast')
    t.textContent = msg
    t.classList.add('show')
    clearTimeout(toast._t)
    toast._t = setTimeout(() => t.classList.remove('show'), 1900)
  }

  function escapeHTML(s) {
    return String(s == null ? '' : s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]))
  }

  function fmtTime(sec) {
    const s = Math.max(0, Math.floor(Number(sec) || 0))
    return Math.floor(s / 60) + ':' + String(s % 60).padStart(2, '0')
  }

  function picId(track) {
    // 洛雪歌单带来的封面直链：后端 pic 接口直接下载（http 开头）
    if (/^https?:\/\//i.test(String(track.pic_url || ''))) return track.pic_url
    // 网易云曲目：后端直接按歌曲 id 取官方封面；其它源沿用 pic_url 里的封面 id
    const src = String(track.source || '')
    if (src === 'netease' || src === 'wy') return track.id
    const m = String(track.pic_url || '').match(/[?&]id=([^&]+)/)
    return m ? decodeURIComponent(m[1]) : track.id
  }

  // 封面统一走后端代理（后端有地址缓存 + 图片缓存，浏览器再缓存一周）
  function picUrl(track, size) {
    return '/api/pic?source=' + encodeURIComponent(track.source) +
      '&id=' + encodeURIComponent(picId(track)) +
      '&size=' + (size || 300)
  }

  function artistText(track) {
    return (track.artists || []).join(' / ') || '未知歌手'
  }

  function heartIcon(filled) {
    return filled
      ? '<path d="' + HEART_PATH + '" fill="currentColor"/>'
      : '<path d="' + HEART_PATH + '" fill="none" stroke="currentColor" stroke-width="1.8"/>'
  }

  // ========================================================================
  // 定向音频输出：非默认设备时，WebAudio 抓取 PCM -> 本地 WebSocket -> Rust cpal
  // ========================================================================
  function route() { return state.route }

  async function ensureAudioContext() {
    const r = route()
    if (!r.ctx) {
      const AC = window.AudioContext || window.webkitAudioContext
      if (!AC) throw new Error('当前环境不支持音频路由')
      const ctx = new AC({ latencyHint: 'playback' })
      const source = ctx.createMediaElementSource(audio)
      const processor = ctx.createScriptProcessor(2048, 2, 2)
      processor.onaudioprocess = (ev) => {
        if (r.mode !== 'custom') return
        const ws = r.ws
        if (!ws || ws.readyState !== 1 || ws.bufferedAmount > 256 * 1024) return
        const inL = ev.inputBuffer.getChannelData(0)
        const inR = ev.inputBuffer.numberOfChannels > 1 ? ev.inputBuffer.getChannelData(1) : inL
        const frames = ev.inputBuffer.length
        const out = new Float32Array(frames * 2)
        for (let i = 0; i < frames; i++) {
          out[i * 2] = inL[i]
          out[i * 2 + 1] = inR[i]
        }
        try { ws.send(out.buffer) } catch (e) { /* 忽略瞬时发送失败 */ }
      }
      r.ctx = ctx
      r.source = source
      r.processor = processor
      source.connect(ctx.destination) // 默认路由：直接接系统默认输出
    }
    if (r.ctx.state === 'suspended') {
      try { await r.ctx.resume() } catch (e) { /* 交由下一次用户操作恢复 */ }
    }
    return r
  }

  function openOutputStream(device, sampleRate) {
    return new Promise((resolve, reject) => {
      let ws
      try {
        ws = new WebSocket((location.protocol === 'https:' ? 'wss://' : 'ws://') + location.host + '/api/audio-stream')
      } catch (e) { reject(e); return }
      ws.binaryType = 'arraybuffer'
      let settled = false
      const timer = setTimeout(() => {
        if (settled) return
        settled = true
        try { ws.close() } catch (e) { /* 忽略 */ }
        reject(new Error('打开输出设备超时'))
      }, 5000)
      ws.onopen = () => {
        try { ws.send(JSON.stringify({ device: device, sampleRate: sampleRate || 48000 })) } catch (e) { /* 忽略 */ }
      }
      ws.onmessage = (ev) => {
        if (settled || typeof ev.data !== 'string') return
        if (ev.data.startsWith('ok:')) {
          settled = true
          clearTimeout(timer)
          resolve({ ws: ws, devRate: Number(ev.data.slice(3)) || sampleRate })
        } else if (ev.data.startsWith('err:')) {
          settled = true
          clearTimeout(timer)
          try { ws.close() } catch (e) { /* 忽略 */ }
          reject(new Error(ev.data.slice(4) || '输出设备打开失败'))
        }
      }
      ws.onerror = () => {
        if (settled) return
        settled = true
        clearTimeout(timer)
        reject(new Error('无法连接音频输出服务'))
      }
      ws.onclose = () => {
        if (settled) return
        settled = true
        clearTimeout(timer)
        reject(new Error('音频输出连接已断开'))
      }
    })
  }

  function closeCustomStream() {
    const r = route()
    if (r.ws) {
      try {
        r.ws.onclose = null
        r.ws.onmessage = null
        r.ws.onerror = null
        r.ws.close()
      } catch (e) { /* 忽略 */ }
      r.ws = null
    }
  }

  function useDefaultSink() {
    const r = route()
    r.mode = 'default'
    r.device = null
    if (r.ctx && r.source) {
      try { r.source.disconnect() } catch (e) { /* 忽略 */ }
      try { r.processor.disconnect() } catch (e) { /* 忽略 */ }
      try { r.source.connect(r.ctx.destination) } catch (e) { /* 忽略 */ }
      if (r.ctx.state === 'suspended') r.ctx.resume().catch(() => {})
    }
  }

  let routeSeq = 0
  async function applyOutputDevice(name) {
    const r = route()
    const want = name && name !== '__default__' ? String(name) : '__default__'
    const seq = ++routeSeq
    if (want === '__default__') {
      closeCustomStream()
      useDefaultSink()
      return { ok: true }
    }
    try {
      const ctx = await ensureAudioContext()
      if (ctx.ctx.state === 'suspended') { try { await ctx.ctx.resume() } catch (e) { /* 忽略 */ } }
      if (seq !== routeSeq) return { ok: true }
      const stream = await openOutputStream(want, ctx.ctx.sampleRate)
      if (seq !== routeSeq) {
        try { stream.ws.close() } catch (e) { /* 忽略 */ }
        return { ok: true }
      }
      const oldWs = r.ws
      r.ws = stream.ws
      r.mode = 'custom'
      r.device = want
      try { ctx.source.disconnect() } catch (e) { /* 忽略 */ }
      try { ctx.processor.disconnect() } catch (e) { /* 忽略 */ }
      ctx.source.connect(ctx.processor)
      ctx.processor.connect(ctx.ctx.destination) // 处理器输出保持静音，只负责把 PCM 抽出来
      if (oldWs) { try { oldWs.close() } catch (e) { /* 忽略 */ } }
      stream.ws.onmessage = null
      stream.ws.onerror = () => {}
      const myWs = stream.ws
      stream.ws.onclose = () => {
        if (r.ws !== myWs) return
        r.ws = null
        if (r.mode === 'custom') {
          useDefaultSink()
          if (state.settings.outDevice !== '__default__') {
            state.settings.outDevice = '__default__'
            saveSettings()
            syncSettingsUI()
            loadAudioDevices()
            toast('输出设备连接已断开，已回退系统默认')
          }
        }
      }
      return { ok: true, devRate: stream.devRate }
    } catch (e) {
      if (seq === routeSeq) {
        closeCustomStream()
        useDefaultSink()
      }
      return { ok: false, error: e.message || String(e) }
    }
  }

  function kickAudioContext() {
    const r = route()
    if (r.ctx && r.ctx.state === 'suspended') r.ctx.resume().catch(() => {})
  }

  // 浏览器自动播放策略：无用户手势时 play() 会被拒绝。此时挂一次性手势监听，
  // 用户轻触任意位置（或按任意键）即自动开始播放。
  let pendingAutoPlay = false
  let gestureArmed = false
  function armGestureStart() {
    if (gestureArmed) return
    gestureArmed = true
    const start = () => {
      window.removeEventListener('pointerdown', start, true)
      window.removeEventListener('keydown', start, true)
      gestureArmed = false
      if (pendingAutoPlay && audio.paused && audio.src) {
        pendingAutoPlay = false
        state.suppressToggleUntil = Date.now() + 450
        kickAudioContext()
        audio.play().catch(() => {})
      }
    }
    window.addEventListener('pointerdown', start, true)
    window.addEventListener('keydown', start, true)
  }
  function tryPlay(errorToast) {
    const p = audio.play()
    if (!p || !p.catch) return
    p.then(() => {
      pendingAutoPlay = false
      setPlayIcon(true)
    }).catch((e) => {
      if (e && e.name === 'NotAllowedError') {
        pendingAutoPlay = true
        armGestureStart()
        toast('轻触任意处开始播放')
      } else if (e && e.name !== 'AbortError') {
        setPlayIcon(false)
        if (errorToast) toast(errorToast)
      }
    })
  }

  // ========================================================================
  // 刷歌卡片
  // ========================================================================
  function cardHTML(item, index) {
    const t = item.track
    const cover = picUrl(t, 300)
    const fav = state.favorites.has(t.id)
    return `
      <article class="card" data-index="${index}" data-id="${escapeHTML(t.id)}">
        <div class="card-bg"></div>
        <div class="card-overlay"></div>
        <div class="quality-badge">${escapeHTML((item.quality || '—').toUpperCase())}</div>
        <div class="disc-wrap" title="点击查看歌词">
          <div class="disc"><img src="${cover}" alt="" draggable="false" loading="lazy" decoding="async"></div>
        </div>
        <div class="song-info">
          <div class="song-title">${escapeHTML(t.name)}</div>
          <div class="song-lyric dim" data-lyric></div>
          <div class="song-artist">${escapeHTML(artistText(t))}</div>
          <div class="song-album">${escapeHTML(t.album || '')}</div>
          <div class="reason-chip"><span class="dot"></span>${escapeHTML(item.reason || '为你推荐')}</div>
        </div>
        <div class="actions">
          <div style="text-align:center">
            <button class="action-btn" data-act="lyrics" title="查看歌词" aria-label="查看歌词"><span class="btn-glyph">词</span></button>
          </div>
          <div style="text-align:center">
            <button class="action-btn like ${fav ? 'liked' : ''}" data-act="like" title="${fav ? '取消收藏' : '收藏'}" aria-label="收藏">
              <svg viewBox="0 0 24 24" width="22" height="22">${heartIcon(fav)}</svg>
            </button>
          </div>
          <div style="text-align:center">
            <button class="action-btn dislike" data-act="dislike" title="不喜欢" aria-label="不喜欢">
              <svg viewBox="0 0 24 24" width="22" height="22"><path d="M5 5l14 14M19 5L5 19" stroke="currentColor" stroke-width="2" stroke-linecap="round"/></svg>
            </button>
          </div>
        </div>
        <div class="scroll-hint"><span>上滑听下一首</span><svg viewBox="0 0 24 24" width="14" height="14"><path d="M6 9l6 6 6-6" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/></svg></div>
      </article>`
  }

  function renderNewCards() {
    if (state.rendered >= state.items.length) return
    const frag = document.createDocumentFragment()
    for (let i = state.rendered; i < state.items.length; i++) {
      const wrap = document.createElement('div')
      wrap.innerHTML = cardHTML(state.items[i], i)
      frag.appendChild(wrap.firstElementChild)
    }
    state.rendered = state.items.length
    feed.appendChild(frag)
    observeCards()
  }

  let observer
  function observeCards() {
    if (observer) observer.disconnect()
    observer = new IntersectionObserver((entries) => {
      if (state.view !== 'feed') return
      entries.forEach((e) => {
        if (e.isIntersecting && e.intersectionRatio > 0.6) {
          playCard(Number(e.target.dataset.index))
        }
      })
    }, { root: feed, threshold: [0.6] })
    feed.querySelectorAll('.card').forEach((c) => observer.observe(c))
  }

  async function loadFeed() {
    if (state.loading) return
    state.loading = true
    try {
      const res = await fetch('/api/feed?n=8&quality=' + encodeURIComponent(state.settings.quality || '320k'))
      const data = await res.json()
      const items = (data.items || []).filter((x) => x.url)
      if (!items.length) {
        toast('暂时没有可播放的歌曲，稍后再试')
      } else {
        state.items.push(...items)
        renderNewCards()
        if (state.currentIndex < 0 && !state.nowPlaying) {
          setTimeout(() => { if (state.currentIndex < 0 && !state.nowPlaying) playCard(0) }, 250)
        }
      }
    } catch (e) {
      toast('加载失败：' + e.message)
    } finally {
      state.loading = false
      state.feedLoading = false
      $('feedLoading').style.display = 'none'
      ensurePump()
    }
  }

  // 只给当前卡片及相邻卡片准备背景：莫奈取色（来自封面）先铺底，高分辨率封面加载完成后直接作为清晰背景
  function ensureCard(index) {
    for (const i of [index - 1, index, index + 1, index + 2]) {
      const item = state.items[i]
      if (!item) continue
      const card = feed.querySelector('.card[data-index="' + i + '"]')
      if (!card) continue
      const bg = card.querySelector('.card-bg')
      if (bg && !bg.dataset.applied) {
        bg.dataset.applied = '1'
        applyMonet(card, item.track)
        loadPhotoVar(bg, '--card-photo', item.track, 1000)
      }
    }
  }

  // 预加载后面两首的封面（后端已缓存，浏览器缓存命中后切换秒出）
  function preloadAround(index) {
    for (const i of [index + 1, index + 2]) {
      const item = state.items[i]
      if (!item) continue
      const key = item.track.source + '|' + item.track.id
      if (state.preloaded.has(key)) continue
      state.preloaded.add(key)
      const img = new Image()
      img.decoding = 'async'
      img.src = picUrl(item.track, 300)
    }
    if (index >= state.items.length - 2) loadFeed()
  }

  function updateSpin(playing) {
    let spin = null
    feed.querySelectorAll('.card').forEach((c) => {
      const active = state.currentIndex >= 0 && Number(c.dataset.index) === state.currentIndex
      const disc = c.querySelector('.disc')
      if (!disc) return
      disc.classList.toggle('spinning', active && playing)
      if (active) spin = disc
    })
    state.spinDisc = playing ? spin : null
    if (state.spinDisc) {
      state.lastSpinAt = 0
      ensurePump()
    }
  }

  // 唱片旋转：JS 120Hz 泵按真实时间推进角度（暂停即停，不再依赖无限 CSS 动画）
  function paintDiscSpin(now) {
    const disc = state.spinDisc
    if (!disc) return
    if (state.lastSpinAt) {
      const dt = Math.min(0.1, Math.max(0, (now - state.lastSpinAt) / 1000))
      state.discAngle = (state.discAngle + (dt / 16) * 360) % 360
    }
    state.lastSpinAt = now
    disc.style.transform = 'rotate(' + state.discAngle.toFixed(2) + 'deg)'
  }

  // 卡片歌名下方的实时歌词：显示当前句（无歌词时给出提示）
  function cardLyricText() {
    const np = state.nowPlaying
    if (!np) return ''
    const lyr = state.lyrics
    if (lyr.loading) return '歌词加载中…'
    if (!lyr.lines.length) return lyr.error ? '暂无歌词' : '纯音乐，请欣赏'
    const idx = lyr.index >= 0 && lyr.lines[lyr.index] ? lyr.index : 0
    return lyr.lines[idx] ? lyr.lines[idx].text : ''
  }

  function updateCardLyric(force) {
    if (state.currentIndex < 0) return
    const card = feed.querySelector('.card[data-index="' + state.currentIndex + '"]')
    if (!card) return
    const el = card.querySelector('.song-lyric')
    if (!el) return
    const text = cardLyricText()
    const shouldDim = !(state.lyrics.lines.length > 0 && state.lyrics.index >= 0)
    const changed = el.textContent !== text
    if (!force && !changed && el.classList.contains('dim') === shouldDim) return
    el.textContent = text
    el.classList.toggle('dim', shouldDim)
    if (!changed && !force) return
    el.classList.remove('swap')
    void el.offsetWidth
    el.classList.add('swap')
  }

  function playCard(index) {
    if (index === state.currentIndex) return
    const item = state.items[index]
    if (!item) return

    // 离开上一首：按实际收听时长 / 完成度上报（听够了算 listen，几秒内划走计入划过次数）
    finishListen('switch')

    playSeq++
    queueFailStreak = 0
    state.queue = emptyQueue()
    state.currentIndex = index
    updateSpin(false) // 清掉上一张卡片的旋转状态，等音频真正开始播放后再启动新唱片
    const t = item.track
    state.nowPlaying = { track: t, url: item.url }
    $('miniCover').src = picUrl(t, 300)
    $('miniTitle').textContent = t.name
    $('miniArtist').textContent = artistText(t)

    ensureCard(index)
    preloadAround(index)
    state.discAngle = 0
    state.lastSpinAt = 0
    const activeDisc = feed.querySelector('.card[data-index="' + index + '"] .disc')
    if (activeDisc) activeDisc.style.transform = 'rotate(0deg)'
    loadLyrics(t)
    updateCardLyric(true)
    updatePlayingHighlights()
    if (state.lyricsOpen) renderLyricsPanel()

    kickAudioContext()
    audio.src = item.url
    beginListen(t)
    paintProgress(0)
    tryPlay('点击播放按钮开始')
    pushDesktopState(true)
  }

  function setPlayIcon(playing) {
    const play = '<path d="M8 5v14l11-7z" fill="currentColor"/>'
    const pause = '<path d="M6 5h4v14H6zM14 5h4v14h-4z" fill="currentColor"/>'
    $('miniPlayIcon').innerHTML = playing ? pause : play
    $('lyricsPlayIcon').innerHTML = playing ? pause : play
  }

  // ---------- 迷你播放器进度条：点击 / 拖动跳转 ----------
  const progressTrack = $('progressTrack')
  let miniDrag = null

  function progressRatio() {
    const dur = audio.duration
    if (!isFinite(dur) || dur <= 0) return null
    return Math.max(0, Math.min(1, (audio.currentTime || 0) / dur))
  }

  function paintProgress(ratio) {
    const r = ratio == null ? 0 : Math.max(0, Math.min(1, ratio))
    const pct = (r * 100).toFixed(2) + '%'
    const fill = $('progressFill')
    const thumb = $('progressThumb')
    if (fill) fill.style.width = pct
    if (thumb) thumb.style.left = pct
    if (progressTrack) progressTrack.setAttribute('aria-valuenow', String(Math.round(r * 100)))
  }

  function ratioFromClientX(clientX) {
    const rect = progressTrack.getBoundingClientRect()
    if (!rect.width) return 0
    return Math.max(0, Math.min(1, (clientX - rect.left) / rect.width))
  }

  function seekToRatio(ratio) {
    const dur = audio.duration
    if (!isFinite(dur) || dur <= 0) return false
    try {
      audio.currentTime = Math.max(0, Math.min(dur, ratio * dur))
    } catch (e) {
      return false
    }
    paintProgress(ratio)
    return true
  }

  // 拖动期间只做视觉预览（不发网络 seek），松手时一次性提交跳转，避免流式音频反复卡顿
  function endMiniDrag(commit) {
    if (!miniDrag) return
    const d = miniDrag
    miniDrag = null
    state.miniSeeking = false
    progressTrack.classList.remove('dragging')
    if (commit && seekToRatio(d.ratio)) {
      if (state.lyricsOpen) updateLyricsProgressUI()
      updateLyricsAt(audio.currentTime - (Number(state.settings.lyricOffset) || 0), true)
    } else {
      paintProgress(progressRatio())
    }
  }

  if (progressTrack) {
    progressTrack.addEventListener('pointerdown', (e) => {
      if (e.pointerType === 'mouse' && e.button !== 0) return
      const dur = audio.duration
      if (!isFinite(dur) || dur <= 0) {
        if (audio.src) toast('音频时长未就绪，请稍后再试')
        return
      }
      e.preventDefault()
      try { progressTrack.setPointerCapture(e.pointerId) } catch (err) { /* 忽略 */ }
      miniDrag = { id: e.pointerId, ratio: ratioFromClientX(e.clientX) }
      state.miniSeeking = true
      progressTrack.classList.add('dragging')
      paintProgress(miniDrag.ratio)
    })
    progressTrack.addEventListener('pointermove', (e) => {
      if (!miniDrag || e.pointerId !== miniDrag.id) return
      miniDrag.ratio = ratioFromClientX(e.clientX)
      paintProgress(miniDrag.ratio)
    })
    progressTrack.addEventListener('pointerup', (e) => {
      if (miniDrag && e.pointerId === miniDrag.id) endMiniDrag(true)
    })
    progressTrack.addEventListener('pointercancel', (e) => {
      if (miniDrag && e.pointerId === miniDrag.id) endMiniDrag(false)
    })
    progressTrack.addEventListener('lostpointercapture', () => {
      if (miniDrag) endMiniDrag(true)
    })
    progressTrack.addEventListener('keydown', (e) => {
      const dur = audio.duration
      if (!isFinite(dur) || dur <= 0) return
      if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(e.key)) return
      e.preventDefault()
      let t = audio.currentTime || 0
      if (e.key === 'Home') t = 0
      else if (e.key === 'End') t = Math.max(0, dur - 0.2)
      else t = Math.max(0, Math.min(dur - 0.05, t + (e.key === 'ArrowRight' ? 5 : -5)))
      try { audio.currentTime = t } catch (err) { return }
      paintProgress(progressRatio())
      if (state.lyricsOpen) updateLyricsProgressUI()
    })
  }
  window.addEventListener('pointerup', (e) => {
    if (miniDrag && e.pointerId === miniDrag.id) endMiniDrag(true)
  })

  audio.addEventListener('play', () => {
    setPlayIcon(true)
    kickAudioContext()
    updateSpin(true)
    ensurePump()
    pushDesktopState(true)
  })
  audio.addEventListener('pause', () => {
    setPlayIcon(false)
    updateSpin(false)
    pushDesktopState(true)
  })
  audio.addEventListener('ended', () => {
    finishListen('ended')
    const q = state.queue
    // 单曲循环：本首结束后从头再播（手动点下一首仍会切歌）
    if (q.kind && q.mode === 'one' && q.tracks.length && q.pos >= 0) {
      const cur = q.tracks[q.order[q.pos]]
      if (cur) {
        try { audio.currentTime = 0 } catch (e) { /* 忽略 */ }
        beginListen(cur)
        audio.play().catch(() => {})
        return
      }
    }
    // 收藏 / 歌单 / 搜索队列：按顺序或随机自动连播下一首
    if (playNextInQueue()) return
    pushDesktopState(true)
    if (state.currentIndex >= 0) {
      const next = state.currentIndex + 1
      if (next < state.items.length) scrollToCard(next)
      else loadFeed().then(() => scrollToCard(state.currentIndex + 1))
    } else {
      setPlayIcon(false)
      updateSpin(false)
    }
  })
  audio.addEventListener('error', () => {
    if (audio.src && audio.error) toast('音频加载失败，试试下一首')
  })
  audio.addEventListener('timeupdate', () => {
    accumulateListen()
    if (state.miniSeeking) return
    paintProgress(progressRatio())
    if (audio.paused) updateLyricsAt(audio.currentTime - (Number(state.settings.lyricOffset) || 0), true)
  })
  audio.addEventListener('seeked', () => {
    if (state.miniSeeking) return
    paintProgress(progressRatio())
    updateLyricsAt(audio.currentTime - (Number(state.settings.lyricOffset) || 0), true)
  })
  audio.addEventListener('loadedmetadata', () => {
    if (!state.miniSeeking) paintProgress(progressRatio())
  })
  audio.addEventListener('durationchange', () => {
    if (!state.miniSeeking) paintProgress(progressRatio())
  })

  function scrollToCard(index) {
    const card = feed.querySelector('.card[data-index="' + index + '"]')
    if (card) card.scrollIntoView({ behavior: 'smooth' })
  }

  $('miniPlay').addEventListener('click', () => {
    if (Date.now() < (state.suppressToggleUntil || 0)) return
    if (audio.paused) {
      pendingAutoPlay = false
      kickAudioContext()
      audio.play().catch(() => toast('播放失败'))
    } else audio.pause()
  })
  $('miniCover').addEventListener('click', openLyrics)
  $('miniInfo').addEventListener('click', openLyrics)
  $('miniLyricBtn').addEventListener('click', () => {
    if (state.lyricsOpen) closeLyrics()
    else openLyrics()
  })

  window.addEventListener('keydown', (e) => {
    const tag = e.target && e.target.tagName
    const typing = tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT'
    if (e.code === 'Escape') {
      if ($('confirmSheet').classList.contains('show') || $('promptSheet').classList.contains('show')) {
        if (modalResolve) modalResolve(false)
      } else if ($('settingsSheet').classList.contains('show')) closeSettings()
      else if ($('importSheet').classList.contains('show')) closeImport()
      else if (state.lyricsOpen) closeLyrics()
      return
    }
    if (e.code === 'Space' && !typing) {
      e.preventDefault()
      if (audio.paused) audio.play().catch(() => {})
      else audio.pause()
    }
  })

  // ========================================================================
  // 自定义弹窗（替代原生 confirm/prompt：不再弹出显示 127.0.0.1 来源的系统窗口）
  // ========================================================================
  let modalResolve = null

  function openModal(id, title, body, okLabel, preset) {
    return new Promise((resolve) => {
      const sheet = $(id)
      modalResolve = (ok) => {
        sheet.classList.remove('show')
        const r = modalResolve
        modalResolve = null
        resolve(ok)
        return r
      }
      if (id === 'promptSheet') {
        $('promptTitle').textContent = title || '输入'
        const input = $('promptInput')
        input.value = preset || ''
        input.placeholder = body || ''
        setTimeout(() => { try { input.focus() } catch (e) { /* 忽略 */ } }, 60)
      } else {
        $('confirmTitle').textContent = title || '确认'
        $('confirmBody').textContent = body || ''
      }
      const ok = sheet.querySelector('.modal-ok')
      if (ok) ok.textContent = okLabel || '确定'
      sheet.classList.add('show')
    })
  }

  function uiConfirm(title, body, okLabel) {
    return openModal('confirmSheet', title, body, okLabel)
  }

  function uiPrompt(title, placeholder, preset) {
    return openModal('promptSheet', title, placeholder, '确定', preset).then((ok) => {
      if (!ok) return null
      return $('promptInput').value.trim()
    })
  }

  function initModals() {
    const bind = (id) => {
      const sheet = $(id)
      if (!sheet) return
      sheet.querySelector('.modal-cancel').addEventListener('click', () => { if (modalResolve) modalResolve(false) })
      sheet.querySelector('.modal-ok').addEventListener('click', () => { if (modalResolve) modalResolve(true) })
      sheet.addEventListener('click', (e) => { if (e.target === sheet && modalResolve) modalResolve(false) })
    }
    bind('confirmSheet')
    bind('promptSheet')
    const input = $('promptInput')
    if (input) {
      input.addEventListener('keydown', (e) => {
        if (e.key === 'Enter') { e.preventDefault(); if (modalResolve) modalResolve(true) }
      })
    }
  }

  // ========================================================================
  // 收藏 = 直接加入「我喜欢的音乐」普通歌单（没有特殊文件夹）
  // ========================================================================
  function updateFavoriteButtons(id) {
    const fav = state.favorites.has(id)
    feed.querySelectorAll('.card').forEach((card) => {
      if (card.dataset.id !== id) return
      const btn = card.querySelector('.action-btn.like')
      if (!btn) return
      btn.classList.toggle('liked', fav)
      btn.title = fav ? '取消收藏' : '收藏'
      const svg = btn.querySelector('svg')
      if (svg) svg.innerHTML = heartIcon(fav)
    })
    updateLyricsFavUI()
  }

  function likedPlaylist() {
    return (state.playlists || []).find((p) => p.source === LIKED_SOURCE) || null
  }

  // 收藏变化后同步歌单页（列表计数 + 歌单详情）
  function refreshFavoriteViews() {
    if (state.view !== 'playlists') return
    refreshPlaylists().then(() => {
      if (state.plDetail && likedPlaylist() && state.plDetail.source === LIKED_SOURCE) {
        state.plDetail = likedPlaylist()
        renderPlaylistDetail()
      }
    })
  }

  async function refreshFavorites() {
    try {
      const res = await fetch('/api/favorites')
      const data = await res.json()
      if (!data.ok) return
      state.favorites = new Map()
      ;(data.items || []).forEach((f) => { state.favorites.set(f.track.id, f) })
      state.favorites.forEach((_, id) => updateFavoriteButtons(id))
      refreshFavoriteViews()
    } catch (e) { /* 保留本地状态 */ }
  }

  async function toggleFavorite(track) {
    const id = track.id
    if (state.favorites.has(id)) {
      const backup = state.favorites.get(id)
      state.favorites.delete(id)
      updateFavoriteButtons(id)
      refreshFavoriteViews()
      try {
        const res = await fetch('/api/favorites?id=' + encodeURIComponent(id) + '&source=' + encodeURIComponent(track.source || ''), { method: 'DELETE' })
        if (!res.ok) throw new Error('delete failed')
        toast('已从「我喜欢的音乐」移除')
      } catch (e) {
        state.favorites.set(id, backup)
        updateFavoriteButtons(id)
        refreshFavoriteViews()
        toast('操作失败，请重试')
      }
      return
    }
    state.favorites.set(id, { track, saved_at: Math.floor(Date.now() / 1000) })
    updateFavoriteButtons(id)
    refreshFavoriteViews()
    try {
      const res = await fetch('/api/favorites', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(track)
      })
      const data = await res.json()
      if (!data.ok) throw new Error('save failed')
      sendFeedback(track, 'like')
      toast('已添加到歌单「我喜欢的音乐」')
    } catch (e) {
      state.favorites.delete(id)
      updateFavoriteButtons(id)
      refreshFavoriteViews()
      toast('收藏失败，请重试')
    }
  }

  // 卡片按钮事件（委托）
  feed.addEventListener('click', (e) => {
    const btn = e.target.closest('.action-btn')
    if (btn) {
      const card = btn.closest('.card')
      const index = Number(card.dataset.index)
      const item = state.items[index]
      if (!item) return
      const act = btn.dataset.act
      if (act === 'like') {
        toggleFavorite(item.track)
      } else if (act === 'dislike') {
        if (!state.disliked.has(item.track.id)) {
          state.disliked.add(item.track.id)
          btn.classList.add('disliked')
          sendFeedback(item.track, 'dislike')
          toast('会减少类似推荐')
        }
      } else if (act === 'lyrics') {
        openLyrics()
      }
      return
    }
    if (e.target.closest('.disc-wrap')) openLyrics()
  })

  // ---------- 收听行为统计（听歌时长 / 完成度 / 划过次数）----------
  // 每首歌开始播放时建立记录，切歌 / 播完 / 退出时上报后端：
  // 听够（≥8 秒或 ≥12%）按 listen 上报时长与完成度；几秒内划走按 skip 上报（计入划过次数）。
  function beginListen(track) {
    if (!track) return
    state.listen = { track: track, secs: 0, lastT: null }
  }

  function accumulateListen() {
    const L = state.listen
    if (!L) return
    if (audio.paused) { L.lastT = null; return }
    const ct = Number(audio.currentTime) || 0
    if (L.lastT != null && ct > L.lastT && ct - L.lastT < 1.5) {
      L.secs += (ct - L.lastT)
    }
    L.lastT = ct
  }

  function finishListen(reason, beacon) {
    accumulateListen()
    const L = state.listen
    state.listen = null
    if (!L || !L.track) return
    const dur = isFinite(audio.duration) && audio.duration > 0 ? audio.duration : 0
    const secs = Math.max(0, Math.min(3600, L.secs || 0))
    const ratio = dur > 0 ? Math.max(0, Math.min(1, secs / dur)) : 0
    const ended = reason === 'ended'
    const listened = ended || secs >= 8 || ratio >= 0.12
    const played = secs > 0.05 ? Math.round(secs * 10) / 10 : 0.1 // 0 秒快速划过也给极小正数，明确计入划过
    const payload = {
      track_id: L.track.id,
      artists: L.track.artists || [],
      tags: [],
      action: listened ? 'listen' : 'skip',
      played: played,
      ratio: Math.round(ratio * 1000) / 1000
    }
    const body = JSON.stringify(payload)
    if (beacon) {
      try {
        if (navigator.sendBeacon && navigator.sendBeacon('/api/feedback', new Blob([body], { type: 'application/json' }))) return
      } catch (e) { /* 忽略 */ }
    }
    try {
      fetch('/api/feedback', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: body,
        keepalive: !!beacon
      }).catch(() => {})
    } catch (e) { /* 忽略 */ }
  }

  function sendFeedback(track, action, extra) {
    const body = Object.assign({
      track_id: track.id,
      artists: track.artists || [],
      tags: [],
      action: action
    }, extra || {})
    fetch('/api/feedback', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body)
    }).catch(() => {})
  }

  // 滚动到底加载更多
  feed.addEventListener('scroll', () => {
    if (feed.scrollTop + feed.clientHeight >= feed.scrollHeight - 500) loadFeed()
  })

  // ========================================================================
  // 页面切换流体形态变换：点击 tab，按钮矩形沿高阻尼贝塞尔曲线无缝变形为
  // 页面面板矩形（位置 / 尺寸 / 圆角全程过渡），同时液态指示器弹性移动
  // ========================================================================
  function placeTabMorph(animate) {
    const seg = $('topTabs')
    const morph = $('tabMorph')
    const active = seg && seg.querySelector('.tab.active')
    if (!seg || !morph || !active) return
    const sr = seg.getBoundingClientRect()
    const ar = active.getBoundingClientRect()
    if (!animate) morph.style.transition = 'none'
    morph.style.left = Math.max(0, ar.left - sr.left) + 'px'
    morph.style.width = ar.width + 'px'
    if (!animate) {
      void morph.offsetWidth
      morph.style.transition = ''
    }
  }

  function morphToView(btn) {
    try {
      const from = btn.getBoundingClientRect()
      const app = $('app')
      const to = app ? app.getBoundingClientRect() : { left: 0, top: 0, width: innerWidth, height: innerHeight }
      const layer = document.createElement('div')
      layer.className = 'morph-layer'
      layer.style.left = from.left + 'px'
      layer.style.top = from.top + 'px'
      layer.style.width = from.width + 'px'
      layer.style.height = from.height + 'px'
      layer.style.borderRadius = '999px'
      document.body.appendChild(layer)
      // 双 rAF 确保初始帧已提交，再触发过渡（尺寸 + 圆角 + 位置全程无缝）
      requestAnimationFrame(() => {
        requestAnimationFrame(() => {
          layer.classList.add('morphing')
          layer.style.left = to.left + 'px'
          layer.style.top = to.top + 'px'
          layer.style.width = to.width + 'px'
          layer.style.height = to.height + 'px'
          layer.style.borderRadius = '36px'
          layer.style.opacity = '0'
        })
      })
      setTimeout(() => layer.remove(), 620)
    } catch (e) { /* 动画异常不影响页面切换 */ }
  }

  function enterView(el) {
    if (!el) return
    el.classList.remove('view-enter')
    void el.offsetWidth
    el.classList.add('view-enter')
  }

  // 标签切换：推荐 / 搜索 / 歌单（收藏已并入「我喜欢的音乐」普通歌单）
  function showTab(name, fromBtn) {
    state.view = name
    const app = $('app')
    if (app) app.classList.toggle('on-feed', name === 'feed')
    document.querySelectorAll('.tab').forEach((t) => t.classList.toggle('active', t.dataset.tab === name))
    placeTabMorph(true)
    if (fromBtn) morphToView(fromBtn)
    $('searchView').classList.toggle('show', name === 'search')
    $('playlistsView').classList.toggle('show', name === 'playlists')
    feed.style.display = name === 'feed' ? 'block' : 'none'
    $('miniPlayer').style.display = 'flex'
    enterView(name === 'search' ? $('searchView') : (name === 'playlists' ? $('playlistsView') : feed))
    if (name === 'search') setTimeout(() => $('searchInput').focus(), 50)
    if (name === 'playlists') {
      closePlaylistDetail()
      refreshPlaylists()
      refreshFavorites()
    } else {
      closePlaylistDetail()
    }
    if (name === 'feed') updatePlayingHighlights()
    updateAmbient(performance.now())
    ensurePump()
  }
  document.querySelectorAll('.tab').forEach((tab) => {
    tab.addEventListener('click', () => showTab(tab.dataset.tab, tab))
  })

  // 搜索：洛雪式多平台搜索（聚合 / 小芸 / 小秋 / 小蜗 / 小狗 / 小蜜）
  let searchTimer
  state.searchSource = 'all'
  $('searchTabs').addEventListener('click', (e) => {
    const btn = e.target.closest('.st-tab')
    if (!btn) return
    const src = btn.dataset.src
    if (!SEARCH_SOURCES.includes(src) || state.searchSource === src) return
    state.searchSource = src
    $('searchTabs').querySelectorAll('.st-tab').forEach((b) => b.classList.toggle('active', b === btn))
    const q = $('searchInput').value.trim()
    if (q) doSearch(q)
  })
  $('searchInput').addEventListener('input', (e) => {
    const q = e.target.value.trim()
    $('searchClear').style.display = q ? 'flex' : 'none'
    clearTimeout(searchTimer)
    if (!q) {
      $('searchResults').innerHTML = '<div class="empty-state">输入关键词开始搜索</div>'
      return
    }
    searchTimer = setTimeout(() => doSearch(q), 400)
  })
  $('searchClear').addEventListener('click', () => {
    $('searchInput').value = ''
    $('searchClear').style.display = 'none'
    $('searchResults').innerHTML = '<div class="empty-state">输入关键词开始搜索</div>'
  })

  function sourceLabelOf(t) {
    return SOURCE_LABELS[String(t.source || '')] || ''
  }

  async function doSearch(q) {
    $('searchResults').innerHTML = '<div class="empty-state">搜索中…</div>'
    try {
      const res = await fetch('/api/search?q=' + encodeURIComponent(q) + '&source=' + encodeURIComponent(state.searchSource || 'all'))
      const data = await res.json()
      if (!data.ok || !data.tracks || !data.tracks.length) {
        $('searchResults').innerHTML = '<div class="empty-state">没有找到相关歌曲</div>'
        return
      }
      $('searchResults').innerHTML = data.tracks.map((t, i) => {
        const cover = picUrl(t, 160)
        const label = sourceLabelOf(t)
        return `<div class="result-item" data-i="${i}" data-key="${escapeHTML(t.source + '|' + t.id)}">
          <img class="result-cover" src="${cover}" alt="" loading="lazy" decoding="async">
          <div class="result-main">
            <div class="result-name">${escapeHTML(t.name)}</div>
            <div class="result-sub">${label ? '<span class="result-src">' + escapeHTML(label) + '</span>' : ''}${escapeHTML(artistText(t))}${t.album ? ' · ' + escapeHTML(t.album) : ''}</div>
          </div>
          <div class="result-play"><svg viewBox="0 0 24 24" width="18" height="18"><path d="M9 6v12l9-6z" fill="currentColor"/></svg></div>
        </div>`
      }).join('')
      $('searchResults').querySelectorAll('.result-item').forEach((row) => {
        row.addEventListener('click', () => {
          playQueueTrack('search', data.tracks, Number(row.dataset.i), 'order')
        })
      })
    } catch (e) {
      $('searchResults').innerHTML = '<div class="empty-state">搜索失败：' + escapeHTML(e.message) + '</div>'
    }
  }

  // ========================================================================
  // 播放队列：收藏 / 歌单 / 搜索结果（顺序或随机自动连播）
  // ========================================================================
  function emptyQueue() {
    return { kind: '', tracks: [], order: [], pos: -1, mode: 'order' }
  }

  function shuffled(n) {
    const a = []
    for (let i = 0; i < n; i++) a.push(i)
    for (let i = n - 1; i > 0; i--) {
      const j = Math.floor(Math.random() * (i + 1))
      const t = a[i]
      a[i] = a[j]
      a[j] = t
    }
    return a
  }

  // 生成播放队列：随机模式下把用户点击的那首排在最前，其余洗牌；单曲循环按顺序排列（播完自动重播本首）
  function buildQueue(kind, tracks, mode, startIndex) {
    const n = tracks.length
    const m = mode === 'shuffle' ? 'shuffle' : (mode === 'one' ? 'one' : 'order')
    const order = m === 'shuffle'
      ? [startIndex].concat(shuffled(n).filter((i) => i !== startIndex))
      : Array.from({ length: n }, (_, i) => i)
    return { kind: kind || '', tracks: tracks.slice(), order: order, pos: order.indexOf(startIndex), mode: m }
  }

  // 切换播放方式时保留当前歌曲：随机 -> 当前歌在最前、其余重新洗牌；顺序/单曲循环 -> 回到列表顺序
  function setQueueMode(kind, mode) {
    const q = state.queue
    if (q.kind !== kind || !q.tracks.length) return
    const cur = q.pos >= 0 ? q.order[q.pos] : -1
    q.mode = mode === 'shuffle' ? 'shuffle' : (mode === 'one' ? 'one' : 'order')
    if (q.mode === 'shuffle') {
      const rest = shuffled(q.tracks.length).filter((i) => i !== cur)
      q.order = cur >= 0 ? [cur].concat(rest) : rest
      q.pos = cur >= 0 ? 0 : -1
    } else {
      q.order = Array.from({ length: q.tracks.length }, (_, i) => i)
      q.pos = cur >= 0 ? q.order.indexOf(cur) : -1
    }
  }

  function updatePlayingHighlights() {
    const np = state.nowPlaying
    const key = np && np.track ? np.track.source + '|' + np.track.id : ''
    document.querySelectorAll('.fav-item, #plTracks .result-item, #searchResults .result-item').forEach((row) => {
      row.classList.toggle('playing', !!key && row.dataset.key === key)
    })
  }

  let playSeq = 0
  let queueFailStreak = 0
  // 换歌时先停掉旧音频并清空地址，避免解析新地址的间隙里旧歌串台
  function stopAudio() {
    try { audio.pause() } catch (e) { /* 忽略 */ }
    try {
      audio.removeAttribute('src')
      audio.load()
    } catch (e) { /* 忽略 */ }
    paintProgress(0)
    setPlayIcon(false)
  }

  // 统一播放入口：解析播放地址 -> 播放 -> 同步迷你播放器 / 歌词 / 卡片
  async function startTrack(track) {
    const seq = ++playSeq
    pendingAutoPlay = false
    finishListen('switch')
    state.currentIndex = -1
    state.nowPlaying = { track: track, url: '' }
    updateSpin(false)
    stopAudio()
    $('miniCover').src = picUrl(track, 300)
    $('miniTitle').textContent = track.name
    $('miniArtist').textContent = artistText(track)
    loadLyrics(track)
    updateCardLyric(true)
    updatePlayingHighlights()
    if (state.lyricsOpen) renderLyricsPanel()
    pushDesktopState(true)
    toast('正在解析播放地址…')
    try {
      const res = await fetch('/api/url?id=' + encodeURIComponent(track.id) +
        '&source=' + encodeURIComponent(track.source) +
        '&name=' + encodeURIComponent(track.name) +
        '&singer=' + encodeURIComponent((track.artists || [])[0] || '') +
        '&quality=' + encodeURIComponent(state.settings.quality || '320k'))
      const data = await res.json()
      if (seq !== playSeq) return
      if (!data.ok) {
        state.listen = null // 取链失败不计入划过/收听行为
        setPlayIcon(false)
        toast('无法播放：' + track.name + '（' + (data.error || '未知错误') + '）')
        // 队列里遇到取链失败的歌自动跳过，最多连续跳 3 首，避免整单卡死
        if (state.queue.kind && queueFailStreak < 3) {
          queueFailStreak++
          if (playNextInQueue()) return
        }
        queueFailStreak = 0
        return
      }
      queueFailStreak = 0
      state.nowPlaying = { track: track, url: data.url }
      kickAudioContext()
      audio.src = data.url
      beginListen(track)
      paintProgress(0)
      pendingAutoPlay = false
      audio.play().then(() => {
        if (seq !== playSeq) return
        setPlayIcon(true)
        toast('正在播放：' + track.name + (data.quality ? ' · ' + String(data.quality).toUpperCase() : ''))
      }).catch((e) => {
        if (seq !== playSeq) return
        if (e && e.name === 'NotAllowedError') {
          pendingAutoPlay = true
          armGestureStart()
          toast('轻触任意处开始播放')
        } else if (!e || e.name !== 'AbortError') {
          toast('点击播放按钮开始')
        }
      })
      pushDesktopState(true)
    } catch (e) {
      if (seq === playSeq) {
        state.listen = null
        toast('播放失败：' + e.message)
      }
    }
  }

  function playQueueAt(pos) {
    const q = state.queue
    if (!q.tracks.length || !q.order.length) return false
    if (pos < 0 || pos >= q.order.length) return false
    const track = q.tracks[q.order[pos]]
    if (!track) return false
    q.pos = pos
    startTrack(track)
    return true
  }

  function playQueueTrack(kind, tracks, index, mode) {
    if (!Array.isArray(tracks) || !tracks.length) return
    queueFailStreak = 0
    const n = tracks.length
    const idx = Math.max(0, Math.min(n - 1, Number(index) || 0))
    state.queue = buildQueue(kind, tracks, mode, idx)
    playQueueAt(state.queue.pos >= 0 ? state.queue.pos : 0)
  }

  // 队列自动连播：顺序/单曲循环模式播到末尾停止（单曲循环的自动重播在 ended 事件里处理）；随机模式播完一轮重新洗牌继续
  function playNextInQueue() {
    const q = state.queue
    if (!q.tracks.length || !q.order.length) return false
    let pos = q.pos + 1
    if (pos >= q.order.length) {
      if (q.mode === 'shuffle') {
        const last = q.order[q.order.length - 1]
        const arr = shuffled(q.tracks.length)
        if (arr.length > 1 && arr[0] === last) {
          const j = 1 + Math.floor(Math.random() * (arr.length - 1))
          const tmp = arr[0]
          arr[0] = arr[j]
          arr[j] = tmp
        }
        q.order = arr
        pos = 0
      } else {
        q.pos = q.order.length - 1
        setPlayIcon(false)
        updateSpin(false)
        pushDesktopState(true)
        toast('列表已播放完')
        return false
      }
    }
    return playQueueAt(pos)
  }

  // ========================================================================
  // 歌单：列表 / 详情 / 导入
  // ========================================================================
  function playlistSourceLabel(src) {
    const s = String(src || '')
    if (s === 'liked') return '收藏'
    if (s === 'local') return '本地歌单'
    if (s === 'lxmc') return '洛雪歌单'
    if (s.indexOf('netease:') === 0) return '网易云歌单'
    return '文本歌单'
  }

  function renderPlaylistList() {
    const list = $('plList')
    if (!list) return
    const items = state.playlists || []
    const sub = $('plSub')
    if (sub) sub.textContent = items.length
      ? '共 ' + items.length + ' 个歌单 · 收藏的歌都在「我喜欢的音乐」'
      : '点「＋ 新建歌单」或「＋ 导入歌单」开始'
    if (!items.length) {
      list.innerHTML = '<div class="empty-state" style="margin-top:26px">还没有歌单<br><span class="empty-sub">收藏的歌会自动进入「我喜欢的音乐」</span></div>'
      return
    }
    list.innerHTML = items.map((p) => {
      const isLiked = p.source === LIKED_SOURCE
      const initial = escapeHTML(String(p.name || '歌').trim().slice(0, 1) || '歌')
      const cover = isLiked
        ? '<div class="pl-cover pl-cover-fav"><svg viewBox="0 0 24 24" width="24" height="24"><path d="' + HEART_PATH + '" fill="currentColor"/></svg></div>'
        : '<div class="pl-cover">' + initial + '</div>'
      const img = (!isLiked && p.cover)
        ? '<img class="pl-cover pl-cover-img" src="' + escapeHTML(p.cover) + '" alt="" loading="lazy" decoding="async" referrerpolicy="no-referrer" onerror="this.remove()">'
        : ''
      return `<div class="pl-list-item" data-id="${escapeHTML(p.id)}">
        <div class="pl-cover-wrap">${cover}${img}</div>
        <div class="result-main">
          <div class="result-name">${escapeHTML(p.name)}</div>
          <div class="result-sub">${Number(p.count) || 0} 首 · ${playlistSourceLabel(p.source)}</div>
        </div>
        <button class="fav-remove" data-del="${escapeHTML(p.id)}" title="删除歌单" aria-label="删除歌单">
          <svg viewBox="0 0 24 24" width="18" height="18"><path d="M4 7h16M9 7V5h6v2M6 7l1 12h10l1-12" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>
        </button>
      </div>`
    }).join('')
  }

  async function refreshPlaylists() {
    try {
      const data = await (await fetch('/api/playlists')).json()
      state.playlists = (data && data.items) || []
    } catch (e) {
      toast('歌单加载失败：' + e.message)
    }
    renderPlaylistList()
  }

  function closePlaylistDetail() {
    state.plDetail = null
    const detail = $('plDetail')
    const list = $('plList')
    if (detail) detail.style.display = 'none'
    if (list) list.style.display = ''
  }

  function renderPlaylistDetail() {
    const p = state.plDetail
    if (!p) return
    const mode = state.settings.plMode
    $('plDetailName').textContent = p.name || '歌单'
    $('plDetailSub').textContent = (p.tracks || []).length + ' 首 · ' + playlistSourceLabel(p.source) +
      ' · 当前' + (PL_MODE_LABELS[mode] || '顺序') + '播放'
    const box = $('plTracks')
    if (!p.tracks || !p.tracks.length) {
      box.innerHTML = '<div class="pl-empty-inline">这个歌单没有歌曲' +
        (p.source === LIKED_SOURCE ? '，在推荐流或歌词页点 ❤ 收藏的歌都会进入这里' : '') + '</div>'
      return
    }
    box.innerHTML = p.tracks.map((t, i) => {
      const label = sourceLabelOf(t)
      return `<div class="result-item" data-i="${i}" data-key="${escapeHTML(t.source + '|' + t.id)}">
        <img class="result-cover" src="${picUrl(t, 160)}" alt="" loading="lazy" decoding="async">
        <div class="result-main">
          <div class="result-name">${escapeHTML(t.name)}</div>
          <div class="result-sub">${label ? '<span class="result-src">' + escapeHTML(label) + '</span>' : ''}${escapeHTML(artistText(t))}${t.album ? ' · ' + escapeHTML(t.album) : ''}</div>
        </div>
        <button class="fav-remove pl-track-del" data-i="${i}" data-src="${escapeHTML(t.source || '')}" title="从歌单移除" aria-label="从歌单移除">
          <svg viewBox="0 0 24 24" width="18" height="18"><path d="M4 7h16M9 7V5h6v2M6 7l1 12h10l1-12" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>
        </button>
      </div>`
    }).join('')
    box.querySelectorAll('.result-item').forEach((row) => {
      row.addEventListener('click', (e) => {
        if (e.target.closest('.pl-track-del')) return
        playQueueTrack('playlists', p.tracks, Number(row.dataset.i), state.settings.plMode)
      })
    })
    box.querySelectorAll('.pl-track-del').forEach((btn) => {
      btn.addEventListener('click', (e) => {
        e.stopPropagation()
        removePlaylistTrack(p, Number(btn.dataset.i), btn.dataset.src)
      })
    })
    box.scrollTop = 0
    updatePlayingHighlights()
  }

  async function removePlaylistTrack(p, index, trackSource) {
    const t = p.tracks && p.tracks[index]
    if (!t) return
    try {
      const d = await (await fetch('/api/playlist/track?id=' + encodeURIComponent(p.id) +
        '&track_id=' + encodeURIComponent(t.id) +
        '&source=' + encodeURIComponent(trackSource || ''), { method: 'DELETE' })).json()
      if (!d.ok) throw new Error(d.error || '移除失败')
      p.tracks.splice(index, 1)
      // 收藏歌单：同步本地收藏状态与 ♥ 按钮
      if (p.source === LIKED_SOURCE) {
        state.favorites.delete(t.id)
        updateFavoriteButtons(t.id)
      }
      renderPlaylistDetail()
      refreshPlaylists()
      toast('已从「' + p.name + '」移除')
    } catch (e) {
      toast('移除失败：' + e.message)
    }
  }

  async function openPlaylist(id) {
    try {
      const data = await (await fetch('/api/playlist?id=' + encodeURIComponent(id))).json()
      if (!data.ok) {
        toast(data.error || '歌单不存在')
        refreshPlaylists()
        return
      }
      if (state.view !== 'playlists') return
      state.plDetail = data.playlist
      $('plList').style.display = 'none'
      $('plDetail').style.display = 'flex'
      renderPlaylistDetail()
    } catch (e) {
      toast('打开歌单失败：' + e.message)
    }
  }

  async function deletePlaylist(id) {
    const p = (state.playlists || []).find((x) => x.id === id)
    const name = p ? p.name : '这个歌单'
    const ok = await uiConfirm('删除歌单', '确定删除歌单「' + name + '」？删除后无法恢复。', '删除')
    if (!ok) return
    try {
      const data = await (await fetch('/api/playlist?id=' + encodeURIComponent(id), { method: 'DELETE' })).json()
      if (!data.ok) throw new Error(data.error || '删除失败')
      if (state.plDetail && state.plDetail.id === id) closePlaylistDetail()
      toast('已删除歌单')
      refreshPlaylists()
    } catch (e) {
      toast('删除失败：' + e.message)
    }
  }

  async function createPlaylist() {
    const name = await uiPrompt('新建歌单', '给歌单起个名字')
    if (name == null) return
    if (!name) {
      toast('歌单名称不能为空')
      return
    }
    try {
      const res = await fetch('/api/playlist', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ name: name })
      })
      const data = await res.json()
      if (!data.ok) throw new Error(data.error || '创建失败')
      toast('已创建歌单：' + data.playlist.name)
      await refreshPlaylists()
      openPlaylist(data.playlist.id)
    } catch (e) {
      toast('创建失败：' + e.message)
    }
  }

  // ---------- 导入歌单弹层 ----------
  function openImport() {
    $('importSheet').classList.add('show')
    $('importNote').textContent = '支持选择洛雪音乐导出的 .lxmc 歌单文件；网易云歌单链接会读取完整曲目；文本列表按歌名逐首匹配（最多 80 行）。导入后保存在本机，可随时播放并切换顺序 / 随机 / 单曲循环。'
    setTimeout(() => { try { $('importText').focus() } catch (e) { /* 忽略 */ } }, 80)
  }

  function closeImport() {
    $('importSheet').classList.remove('show')
    pendingLxmc = null
  }

  let importing = false
  let pendingLxmc = null // { name, b64 }：选中的 .lxmc 文件，导入时以二进制发后端解析

  async function submitImport() {
    if (importing) return
    const text = $('importText').value.trim()
    const name = $('importName').value.trim()
    if (!text && !pendingLxmc) {
      toast('请选择 .lxmc 文件，或粘贴歌单链接 / 歌曲列表')
      return
    }
    importing = true
    const btn = $('importSubmit')
    const note = $('importNote')
    const prevNote = note.textContent
    btn.disabled = true
    btn.textContent = '导入中…'
    note.textContent = pendingLxmc ? '正在解析洛雪歌单文件…' : '正在读取歌单并匹配曲目：网易云歌单约需几秒，文本列表会逐首搜索，请稍候…'
    try {
      const res = await fetch('/api/playlist/import', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(pendingLxmc
          ? { file_b64: pendingLxmc.b64, name: name || pendingLxmc.name }
          : { text: text, name: name || null })
      })
      const data = await res.json()
      if (!data.ok) throw new Error(data.error || '导入失败')
      const pl = data.playlist
      closeImport()
      $('importText').value = ''
      $('importName').value = ''
      toast('已导入歌单：' + pl.name + '（' + (pl.tracks || []).length + ' 首）')
      if (state.view === 'playlists') {
        await refreshPlaylists()
        openPlaylist(pl.id)
      }
    } catch (e) {
      toast('导入失败：' + e.message)
    } finally {
      importing = false
      pendingLxmc = null
      btn.disabled = false
      btn.textContent = '开始导入'
      note.textContent = prevNote
    }
  }

  function initPlaylistBindings() {
    const bindSeg = (segId, key, kind) => {
      const seg = $(segId)
      if (!seg) return
      seg.addEventListener('click', (e) => {
        const btn = e.target.closest('.seg-btn')
        if (!btn) return
        const raw = btn.dataset.mode
        const mode = raw === 'shuffle' ? 'shuffle' : (raw === 'one' ? 'one' : 'order')
        state.settings[key] = mode
        saveSettings()
        flushSettingsNow(false)
        syncQueueModeUI()
        setQueueMode(kind, mode)
        if (state.plDetail) {
          $('plDetailSub').textContent = (state.plDetail.tracks || []).length + ' 首 · ' +
            playlistSourceLabel(state.plDetail.source) + ' · 当前' + (PL_MODE_LABELS[mode] || '顺序') + '播放'
        }
        toast(mode === 'shuffle' ? '已切换为随机播放' : (mode === 'one' ? '已切换为单曲循环（播完自动重播本首）' : '已切换为顺序播放'))
      })
    }
    bindSeg('plModeSeg', 'plMode', 'playlists')

    const plNew = $('plNewBtn')
    if (plNew) plNew.addEventListener('click', createPlaylist)
    $('plImportBtn').addEventListener('click', openImport)
    $('importClose').addEventListener('click', closeImport)
    $('importSheet').addEventListener('click', (e) => { if (e.target === $('importSheet')) closeImport() })
    $('importFileBtn').addEventListener('click', () => $('importFile').click())
    $('importFile').addEventListener('change', (e) => {
      const f = e.target.files && e.target.files[0]
      e.target.value = ''
      if (!f) return
      const isLxmc = /\.lxmc$/i.test(f.name)
      if (isLxmc) {
        if (f.size > 8 * 1024 * 1024) { toast('洛雪歌单文件过大（上限 8MB）'); return }
        const reader = new FileReader()
        reader.onload = () => {
          try {
            pendingLxmc = { name: f.name.replace(/\.[^.]+$/, '').slice(0, 40), b64: fileToBase64(reader.result) }
            const nm = $('importName')
            if (!nm.value.trim()) nm.value = pendingLxmc.name
            toast('已读取洛雪歌单：' + f.name + '，点「开始导入」')
          } catch (err) {
            toast('读取歌单文件失败')
          }
        }
        reader.onerror = () => toast('读取歌单文件失败')
        reader.readAsArrayBuffer(f)
        return
      }
      if (f.size > 512 * 1024) { toast('文件过大（上限 512KB）'); return }
      const reader = new FileReader()
      reader.onload = () => {
        pendingLxmc = null
        $('importText').value = String(reader.result || '').slice(0, 250000)
        const nm = $('importName')
        if (!nm.value.trim()) nm.value = f.name.replace(/\.[^.]+$/, '').slice(0, 40)
        toast('已读取文件：' + f.name)
      }
      reader.onerror = () => toast('读取文件失败')
      reader.readAsText(f)
    })
    $('importSubmit').addEventListener('click', submitImport)

    $('plBack').addEventListener('click', closePlaylistDetail)
    $('plList').addEventListener('click', (e) => {
      const del = e.target.closest('[data-del]')
      if (del) {
        e.stopPropagation()
        deletePlaylist(del.dataset.del)
        return
      }
      const row = e.target.closest('.pl-list-item')
      if (row) openPlaylist(row.dataset.id)
    })
  }

  // ========================================================================
  // 歌词（软件内歌词页 + 桌面歌词状态推送）
  // ========================================================================
  function parseLRC(src, trSrc) {
    const parse = (text) => {
      const out = []
      String(text || '').split(/\r?\n/).forEach((raw) => {
        const tags = []
        const re = /\[(\d{1,3}):(\d{1,2})(?:[.:](\d{1,3}))?\]/g
        let m
        while ((m = re.exec(raw))) tags.push(m)
        if (!tags.length) return
        const textPart = raw.replace(/\[[^\]]*\]/g, '').trim()
        tags.forEach((x) => {
          const frac = x[3] ? Number((x[3] + '00').slice(0, 3)) / 1000 : 0
          out.push({ t: Number(x[1]) * 60 + Number(x[2]) + frac, text: textPart })
        })
      })
      return out
    }
    const main = parse(src).sort((a, b) => a.t - b.t)
    if (!main.length) return []
    const trMap = new Map()
    parse(trSrc).forEach((l) => { if (l.text) trMap.set(Math.round(l.t * 100), l.text) })
    const lines = []
    for (const l of main) {
      if (!l.text) continue // 跳过空行（间奏）
      const prev = lines[lines.length - 1]
      if (prev && Math.abs(prev.t - l.t) < 0.02 && prev.text === l.text) continue
      lines.push({ t: l.t, text: l.text, tr: trMap.get(Math.round(l.t * 100)) || '' })
    }
    return lines
  }

  let lyricReqSeq = 0
  async function loadLyrics(track) {
    const key = track.source + '|' + track.id
    const seq = ++lyricReqSeq
    state.lyrics = { trackId: key, lines: [], index: -1, loading: true, error: '' }
    if (state.lyricsOpen) renderLyricsPanel()
    pushDesktopState(true)
    try {
      const res = await fetch('/api/lyric?source=' + encodeURIComponent(track.source) + '&id=' + encodeURIComponent(track.id))
      const data = await res.json()
      if (seq !== lyricReqSeq) return
      if (!data.ok) throw new Error(data.error || '歌词接口失败')
      const d = data.data || {}
      const lines = parseLRC(d.lyric, d.tlyric)
      state.lyrics = { trackId: key, lines: lines, index: -1, loading: false, error: '' }
    } catch (e) {
      if (seq !== lyricReqSeq) return
      state.lyrics = { trackId: key, lines: [], index: -1, loading: false, error: e.message || '加载失败' }
    }
    if (state.lyricsOpen) renderLyricsPanel()
    updateCardLyric(true)
    if (state.lyricsOpen || state.desktopOpen) {
      updateLyricsAt(audio.currentTime - (Number(state.settings.lyricOffset) || 0), true)
    }
    pushDesktopState(true)
  }

  function updateLyricsFavUI() {
    const t = state.nowPlaying && state.nowPlaying.track
    const btn = $('lyricsFav')
    if (!btn) return
    const fav = !!(t && state.favorites.has(t.id))
    btn.classList.toggle('liked', fav)
    btn.title = fav ? '取消收藏' : '收藏'
    const svg = btn.querySelector('svg')
    if (svg) svg.innerHTML = heartIcon(fav)
  }

  function renderLyricsPanel() {
    const np = state.nowPlaying
    const t = np && np.track
    const cover = t ? picUrl(t, 300) : ''
    $('lyricsCover').src = cover || ''
    const lv = $('lyricsView')
    const bg = $('lyricsBg')
    if (t) {
      // 清晰高分辨率封面背景 + 莫奈取色兜底（无放大模糊）
      applyMonet(lv, t)
      loadPhotoVar(bg, '--lyrics-photo', t, 1000)
    } else if (bg) {
      bg.style.removeProperty('--lyrics-photo')
    }
    $('lyricsTitle').textContent = t ? t.name : '未播放'
    $('lyricsArtist').textContent = t ? artistText(t) : '选择一首歌开始'
    updateLyricsFavUI()
    const box = $('lyricsLines')
    if (!t) {
      box.innerHTML = '<div class="ly-placeholder">播放一首歌，歌词会显示在这里</div>'
      return
    }
    const lyr = state.lyrics
    if (lyr.loading) {
      box.innerHTML = '<div class="ly-placeholder">歌词加载中…</div>'
      return
    }
    if (!lyr.lines.length) {
      box.innerHTML = '<div class="ly-placeholder">' + (lyr.error ? '歌词加载失败，请稍后再试' : '纯音乐，请欣赏') + '</div>'
      return
    }
    box.innerHTML = lyr.lines.map((l, i) =>
      '<div class="ly-line" data-i="' + i + '"><span class="ly-text">' + escapeHTML(l.text) + '</span>' +
      (l.tr ? '<span class="ly-tr">' + escapeHTML(l.tr) + '</span>' : '') + '</div>'
    ).join('')
    lyr.index = -1
    $('lyricsScroll').scrollTop = 0
  }

  function centerActiveLine(smooth) {
    const scroller = $('lyricsScroll')
    const el = $('lyricsLines').querySelector('.ly-line.active')
    if (!el || !scroller) return
    const top = el.offsetTop - scroller.clientHeight * 0.4 + el.offsetHeight / 2
    scroller.scrollTo({ top: Math.max(0, top), behavior: smooth ? 'smooth' : 'auto' })
  }

  function updateLyricsProgressUI() {
    const dur = audio.duration
    const seek = $('lyricsSeek')
    if (isFinite(dur) && dur > 0) {
      if (!state.seeking) {
        seek.value = Math.round((audio.currentTime / dur) * 1000)
        paintRange(seek)
      }
      $('lyricsDur').textContent = fmtTime(dur)
    } else {
      $('lyricsDur').textContent = '0:00'
    }
    $('lyricsCur').textContent = fmtTime(audio.currentTime || 0)
  }

  function updateLyricsAt(t, force) {
    const lyr = state.lyrics
    const lines = lyr.lines
    const np = state.nowPlaying
    if (np && lines.length) {
      const tt = t + 0.15 // 提前一点点点亮，听感更同步
      let lo = 0
      let hi = lines.length - 1
      let idx = -1
      while (lo <= hi) {
        const mid = (lo + hi) >> 1
        if (lines[mid].t <= tt) { idx = mid; lo = mid + 1 } else hi = mid - 1
      }
      if (idx !== lyr.index || force) {
        lyr.index = idx
        updateCardLyric(false)
        if (state.lyricsOpen) {
          const box = $('lyricsLines')
          if (box) {
            box.querySelectorAll('.ly-line').forEach((el) => {
              el.classList.toggle('active', Number(el.dataset.i) === idx)
            })
            if (idx >= 0 && Date.now() > state.userScrollUntil) centerActiveLine(!force)
          }
        }
        pushDesktopState(true)
      }
      if (state.lyricsOpen && idx >= 0) {
        const cur = lines[idx]
        const nxt = lines[idx + 1]
        const end = nxt ? nxt.t : (isFinite(audio.duration) && audio.duration > cur.t ? audio.duration : cur.t + 6)
        const p = Math.max(0, Math.min(1, (t - cur.t) / Math.max(0.25, end - cur.t)))
        const el = $('lyricsLines').querySelector('.ly-line.active')
        if (el) el.style.setProperty('--p', (p * 100).toFixed(1) + '%')
      }
    }
    if (state.desktopOpen && !audio.paused) pushDesktopState(false)
    if (state.lyricsOpen) updateLyricsProgressUI()
  }

  // ========================================================================
  // 120fps 动画泵：用定时器按 120Hz 推进所有高频视觉（歌词/卡拉OK进度、唱片旋转、
  // 氛围光斑漂移、加载转圈），替代连续 requestAnimationFrame + 无限 CSS 动画。
  // 浏览器已解除 vsync/帧率上限，DOM 变化频率由这里限制在 ≤120 次/秒，避免空转掉帧。
  // ========================================================================
  const FRAME_MS = 1000 / 120
  let pumpTimer = 0
  let pumpNext = 0
  let lastAmbientPaint = 0
  let spinnerEl = null

  function wantsFastPump() {
    if (state.seeking) return true
    if (!state.nowPlaying || audio.paused) return false
    // 推荐流卡片（唱片 + 歌词） / 歌词页 / 桌面歌词 任一需要按帧刷新
    return state.currentIndex >= 0 || state.lyricsOpen || state.desktopOpen
  }
  function ambientShown() {
    return state.view !== 'feed' && !!state.settings.ambient
  }
  function spinnerActive() {
    return !!state.feedLoading
  }
  function frameNeeds() {
    return wantsFastPump() || spinnerActive() || ambientShown()
  }
  function paintSpinner(now) {
    if (!spinnerEl) spinnerEl = document.querySelector('#feedLoading .spinner')
    if (spinnerEl) spinnerEl.style.transform = 'rotate(' + (((now / 800) * 360) % 360).toFixed(1) + 'deg)'
  }
  function pumpFrame() {
    pumpTimer = 0
    const now = performance.now()
    const fast = wantsFastPump()
    if (fast) {
      paintDiscSpin(now)
      if (state.nowPlaying) {
        updateLyricsAt(audio.currentTime - (Number(state.settings.lyricOffset) || 0), false)
      }
    }
    if (spinnerActive()) paintSpinner(now)
    if (ambientShown() && (fast || now - lastAmbientPaint >= 42)) {
      lastAmbientPaint = now
      updateAmbient(now)
    }
    const needFast = wantsFastPump() || spinnerActive()
    if (!frameNeeds()) return
    if (needFast) {
      pumpNext += FRAME_MS
      if (pumpNext < now - 2) pumpNext = now + FRAME_MS
      pumpTimer = setTimeout(pumpFrame, Math.max(0, pumpNext - performance.now()))
    } else {
      pumpTimer = setTimeout(pumpFrame, 42)
    }
  }
  function ensurePump() {
    if (pumpTimer || !frameNeeds()) return
    pumpNext = performance.now()
    pumpTimer = setTimeout(pumpFrame, 4)
  }
  // 兼容旧调用名（打开歌词页 / 桌面歌词 / 初始化时启动泵）
  function startTicker() {
    ensurePump()
  }

  // 氛围光斑漂移：原 CSS keyframes 的等效位移/缩放曲线，由泵驱动
  let ambientEls = null
  function updateAmbient(now) {
    if (!ambientEls) {
      const list = document.querySelectorAll('.ambient .blob')
      if (!list.length) return
      ambientEls = Array.prototype.slice.call(list)
    }
    if (ambientEls.length < 4) return
    if (!state.settings.ambient) {
      ambientEls[0].style.transform = 'translate(40px,30px)'
      ambientEls[1].style.transform = 'none'
      ambientEls[2].style.transform = 'none'
      ambientEls[3].style.transform = 'none'
      return
    }
    const t = now / 1000
    const wave = (period) => 0.5 - 0.5 * Math.cos((t / period) * Math.PI * 2)
    const a = wave(19)
    const b = wave(23)
    const c = wave(27)
    const d = 1 - wave(17)
    ambientEls[0].style.transform = 'translate(' + (70 * a).toFixed(2) + 'px,' + (90 * a).toFixed(2) + 'px) scale(' + (1 + 0.18 * a).toFixed(4) + ')'
    ambientEls[1].style.transform = 'translate(' + (-80 * b).toFixed(2) + 'px,' + (60 * b).toFixed(2) + 'px) scale(' + (1.05 - 0.15 * b).toFixed(4) + ')'
    ambientEls[2].style.transform = 'translate(' + (90 * c).toFixed(2) + 'px,' + (-70 * c).toFixed(2) + 'px) scale(' + (0.95 + 0.2 * c).toFixed(4) + ')'
    ambientEls[3].style.transform = 'translate(' + (-80 * d).toFixed(2) + 'px,' + (60 * d).toFixed(2) + 'px) scale(' + (1.05 - 0.15 * d).toFixed(4) + ')'
  }

  function openLyrics() {
    if (!state.nowPlaying) {
      toast('先播放一首歌吧')
      return
    }
    state.lyricsOpen = true
    $('lyricsView').classList.add('show')
    $('lyricsView').setAttribute('aria-hidden', 'false')
    $('miniLyricBtn').classList.add('on')
    renderLyricsPanel()
    updateLyricsAt(audio.currentTime - (Number(state.settings.lyricOffset) || 0), true)
    updateLyricsProgressUI()
    ensurePump()
  }

  function closeLyrics() {
    state.lyricsOpen = false
    $('lyricsView').classList.remove('show')
    $('lyricsView').setAttribute('aria-hidden', 'true')
    $('miniLyricBtn').classList.remove('on')
  }

  $('lyricsClose').addEventListener('click', closeLyrics)
  $('lyricsFav').addEventListener('click', () => {
    if (state.nowPlaying) toggleFavorite(state.nowPlaying.track)
  })
  $('lyricsPlay').addEventListener('click', () => {
    if (audio.paused) audio.play().catch(() => toast('播放失败'))
    else audio.pause()
  })
  $('lyricsPrev').addEventListener('click', () => {
    const q = state.queue
    if (q.tracks.length && q.pos > 0 && audio.currentTime < 3) {
      playQueueAt(q.pos - 1)
    } else if (state.currentIndex > 0) {
      scrollToCard(state.currentIndex - 1)
    } else if (audio.currentTime > 2) {
      audio.currentTime = 0
    } else {
      toast('已经是第一首了')
    }
  })
  $('lyricsNext').addEventListener('click', async () => {
    if (state.currentIndex >= 0) {
      const next = state.currentIndex + 1
      if (next >= state.items.length) await loadFeed()
      if (state.items[next]) scrollToCard(next)
    } else if (state.queue.tracks.length) {
      playNextInQueue()
    } else {
      audio.currentTime = 0
      toast('当前为收藏/搜索歌曲，重播本首')
    }
  })
  $('lyricsSeek').addEventListener('input', (e) => {
    state.seeking = true
    const dur = audio.duration
    if (isFinite(dur) && dur > 0) {
      const target = (Number(e.target.value) / 1000) * dur
      audio.currentTime = target
      $('lyricsCur').textContent = fmtTime(target)
    }
    paintRange(e.target)
  })
  $('lyricsSeek').addEventListener('change', (e) => {
    state.seeking = false
    paintRange(e.target)
    updateLyricsAt(audio.currentTime - (Number(state.settings.lyricOffset) || 0), true)
    if (!audio.paused) ensurePump()
  })
  $('lyricsLines').addEventListener('click', (e) => {
    const lineEl = e.target.closest('.ly-line')
    if (!lineEl) return
    const lyr = state.lyrics
    const l = lyr.lines[Number(lineEl.dataset.i)]
    if (!l) return
    const off = Number(state.settings.lyricOffset) || 0
    audio.currentTime = Math.max(0, l.t + off)
    state.userScrollUntil = 0
    updateLyricsAt(l.t, true)
    toast('已跳转到：' + l.text.slice(0, 18))
  })
  const markUserScroll = () => { state.userScrollUntil = Date.now() + 2600 }
  $('lyricsScroll').addEventListener('wheel', markUserScroll, { passive: true })
  $('lyricsScroll').addEventListener('touchmove', markUserScroll, { passive: true })

  // ========================================================================
  // 桌面歌词：推送状态 + 开关
  // ========================================================================
  function pushDesktopState(force) {
    if (!state.desktopOpen) return
    const now = performance.now()
    if (!force && now - state.lastDesktopPush < 110) return
    state.lastDesktopPush = now
    const fs = Math.max(18, Math.min(52, Number(state.settings.desktopSize) || 30))
    const np = state.nowPlaying
    let payload
    if (!np) {
      payload = { idle: true, fontSize: fs }
    } else {
      const lyr = state.lyrics
      const idx = lyr.lines.length ? lyr.index : -1
      const off = Number(state.settings.lyricOffset) || 0
      const dur = isFinite(audio.duration) ? audio.duration : 0
      let lineText = np.track.name
      let nextText = ''
      let lineStart = null
      let lineEnd = null
      if (lyr.loading) {
        nextText = '歌词加载中…'
      } else if (!lyr.lines.length) {
        nextText = lyr.error ? '暂无歌词' : '纯音乐 · 请欣赏'
      } else if (idx < 0) {
        nextText = lyr.lines[0].text
      } else {
        lineText = lyr.lines[idx].text
        nextText = lyr.lines[idx + 1] ? lyr.lines[idx + 1].text : ''
        lineStart = lyr.lines[idx].t + off
        lineEnd = lyr.lines[idx + 1] ? lyr.lines[idx + 1].t + off : (dur > lineStart ? dur : lineStart + 6)
      }
      payload = {
        title: np.track.name,
        artist: artistText(np.track),
        playing: !audio.paused,
        fontSize: fs,
        line: lineText,
        next: nextText,
        lineStart: lineStart,
        lineEnd: lineEnd,
        t: audio.currentTime || 0
      }
    }
    fetch('/api/lyrics-state', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
      keepalive: true
    }).catch(() => {})
  }

  async function syncDesktopState() {
    if (Date.now() < state.desktopHoldUntil) return
    try {
      const d = await (await fetch('/api/lyrics-window')).json()
      if (!d.ok) return
      const wasAvail = state.desktopAvailable
      state.desktopAvailable = !!d.available
      if (d.available) {
        // 以后端状态为准（后端已把开关 / 锁定持久化，重启后自动恢复桌面歌词窗与锁定穿透）
        let changed = false
        if (state.desktopOpen !== !!d.open) { state.desktopOpen = !!d.open; changed = true }
        if (state.settings.desktopLyrics !== !!d.open) { state.settings.desktopLyrics = !!d.open; changed = true }
        if (typeof d.locked === 'boolean' && !!state.settings.desktopLock !== !!d.locked) {
          state.settings.desktopLock = !!d.locked
          changed = true
        }
        if (changed) saveSettings()
      } else {
        state.desktopOpen = false
      }
      if (wasAvail !== state.desktopAvailable) {
        syncSettingsUI()
      } else {
        const dl = $('desktopLyricsSw')
        if (dl && document.activeElement !== dl) dl.checked = !!state.settings.desktopLyrics
        const dk = $('desktopLockSw')
        if (dk) {
          dk.checked = !!state.settings.desktopLock
          dk.disabled = !state.desktopAvailable || !state.settings.desktopLyrics || !state.desktopOpen
        }
      }
    } catch (e) { /* 忽略瞬时错误 */ }
  }

  async function setDesktopLyrics(on) {
    on = !!on
    state.desktopHoldUntil = Date.now() + 1500
    if (on && !state.desktopAvailable) {
      state.settings.desktopLyrics = false
      saveSettings()
      syncSettingsUI()
      toast('桌面歌词仅在桌面版可用')
      return
    }
    try {
      const res = await fetch('/api/lyrics-window', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ open: on, locked: on ? !!state.settings.desktopLock : false })
      })
      const d = await res.json()
      if (!d.ok) {
        state.desktopOpen = false
        state.settings.desktopLyrics = false
        saveSettings()
        syncSettingsUI()
        toast(d.error || '桌面歌词开启失败')
        return
      }
      state.desktopOpen = on
      state.settings.desktopLyrics = on
      if (typeof d.locked === 'boolean') state.settings.desktopLock = !!d.locked
      if (!on) state.settings.desktopLock = false
      saveSettings()
      syncSettingsUI()
      if (on) {
        pushLyricsStyle(true)
        updateLyricsAt(audio.currentTime - (Number(state.settings.lyricOffset) || 0), true)
        pushDesktopState(true)
        startTicker()
        toast('桌面歌词已开启')
      } else {
        toast('桌面歌词已关闭')
      }
    } catch (e) {
      state.desktopOpen = false
      state.settings.desktopLyrics = false
      saveSettings()
      syncSettingsUI()
      toast('桌面歌词操作失败')
    }
  }

  async function setDesktopLock(locked) {
    locked = !!locked
    state.desktopHoldUntil = Date.now() + 1500
    state.settings.desktopLock = locked
    saveSettings()
    syncSettingsUI()
    try {
      const res = await fetch('/api/lyrics-window', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ locked: locked })
      })
      const d = await res.json()
      if (!d.ok) throw new Error(d.error || '操作失败')
      if (typeof d.locked === 'boolean') state.settings.desktopLock = !!d.locked
      saveSettings()
      syncSettingsUI()
      toast(locked ? '已锁定：鼠标可穿透歌词操作桌面（重启后保持）' : '已解锁：可拖动歌词')
    } catch (e) {
      state.settings.desktopLock = !locked
      saveSettings()
      syncSettingsUI()
      toast('操作失败：' + e.message)
    }
  }

  // ========================================================================
  // 设置面板
  // ========================================================================
  function setDesktopColor(color, quiet) {
    const hex = normHex(color, '#ffffff')
    if (hex === normHex(state.settings.desktopColor, '#ffffff')) return
    state.settings.desktopColor = hex
    saveSettings()
    flushSettingsNow(false)
    const dsw = $('desktopColorSwatches')
    if (dsw) dsw.querySelectorAll('.swatch').forEach((b) => b.classList.toggle('active', String(b.dataset.color).toLowerCase() === hex))
    const pick = $('desktopColorPick')
    if (pick && String(pick.value).toLowerCase() !== hex) pick.value = hex
    pushLyricsStyle(!quiet)
    if (!quiet) toast('桌面歌词文字颜色已更新')
  }

  function populateFontSelect() {
    const sel = $('desktopFontSel')
    if (!sel) return
    const cur = state.settings.desktopFont || ''
    const list = state.lyricsFonts || []
    const opts = ['<option value="">系统默认字体</option>']
    list.forEach((f) => {
      opts.push('<option value="' + escapeHTML(f.id) + '">' + escapeHTML(f.name) + '</option>')
    })
    const exists = list.some((f) => f.id === cur)
    if (cur && !exists && !state.lyricsFontsLoaded) {
      opts.push('<option value="' + escapeHTML(cur) + '">' + escapeHTML(state.settings.desktopFontName || '自定义字体') + '</option>')
    }
    sel.innerHTML = opts.join('')
    if (cur && exists) {
      sel.value = cur
    } else if (cur && !state.lyricsFontsLoaded) {
      sel.value = cur
    } else {
      if (cur) {
        // 对应字体文件已被删除：恢复系统默认字体
        state.settings.desktopFont = ''
        state.settings.desktopFontName = ''
        saveSettings()
        pushLyricsStyle(true)
      }
      sel.value = ''
    }
    const del = $('fontDeleteBtn')
    if (del) del.disabled = !sel.value
  }

  async function loadLyricsFonts(applyIfChanged) {
    try {
      const d = await (await fetch('/api/lyrics-fonts')).json()
      if (d && d.ok) {
        state.lyricsFonts = Array.isArray(d.fonts) ? d.fonts : []
        state.lyricsFontsLoaded = true
        const before = state.settings.desktopFont
        populateFontSelect()
        if (before !== state.settings.desktopFont || applyIfChanged) pushLyricsStyle(true)
      }
    } catch (e) { /* 忽略：纯浏览器环境无字体接口 */ }
  }

  function fileToBase64(buf) {
    const bytes = new Uint8Array(buf)
    let binary = ''
    const chunk = 0x8000
    for (let i = 0; i < bytes.length; i += chunk) {
      binary += String.fromCharCode.apply(null, bytes.subarray(i, i + chunk))
    }
    return btoa(binary)
  }

  async function importFontFile(file) {
    if (!file) return
    const ext = (String(file.name || '').split('.').pop() || '').toLowerCase()
    if (!['ttf', 'otf', 'woff', 'woff2'].includes(ext)) { toast('仅支持 .ttf / .otf / .woff / .woff2 字体文件'); return }
    if (file.size > 18 * 1024 * 1024) { toast('字体文件不能超过 18MB'); return }
    if (file.size < 1024) { toast('字体文件无效'); return }
    const btn = $('fontImportBtn')
    if (btn) { btn.disabled = true; btn.textContent = '导入中…' }
    try {
      const b64 = fileToBase64(await file.arrayBuffer())
      const res = await fetch('/api/lyrics-font', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ name: file.name, data: b64 })
      })
      const d = await res.json()
      if (!d.ok) { toast(d.error || '导入字体失败'); return }
      state.lyricsFonts = (state.lyricsFonts || []).concat([d.font])
      state.lyricsFontsLoaded = true
      state.settings.desktopFont = d.font.id
      state.settings.desktopFontName = d.font.name
      saveSettings()
      populateFontSelect()
      pushLyricsStyle(true)
      syncSettingsUI()
      toast('字体已导入并应用：' + d.font.name)
    } catch (e) {
      toast('导入字体失败：' + (e && e.message ? e.message : '未知错误'))
    } finally {
      if (btn) { btn.disabled = false; btn.textContent = '导入' }
    }
  }

  async function deleteCurrentFont() {
    const id = state.settings.desktopFont
    if (!id) { toast('当前使用的是系统默认字体'); return }
    try {
      const d = await (await fetch('/api/lyrics-font?id=' + encodeURIComponent(id), { method: 'DELETE' })).json()
      if (!d.ok) { toast(d.error || '删除失败'); return }
      state.lyricsFonts = (state.lyricsFonts || []).filter((f) => f.id !== id)
      state.lyricsFontsLoaded = true
      state.settings.desktopFont = ''
      state.settings.desktopFontName = ''
      saveSettings()
      populateFontSelect()
      pushLyricsStyle(true)
      syncSettingsUI()
      toast('已删除该字体，并恢复系统默认字体')
    } catch (e) { toast('删除字体失败') }
  }

  function paintRange(el) {
    if (!el) return
    const min = Number(el.min || 0)
    const max = Number(el.max || 100)
    const v = Number(el.value)
    const pct = max > min ? ((v - min) / (max - min)) * 100 : 0
    el.style.setProperty('--val', pct.toFixed(1) + '%')
  }

  function normAccent(v) {
    return /^#[0-9a-f]{6}$/i.test(String(v || '')) ? String(v).toLowerCase() : '#0a84ff'
  }
  function hexToRgb(hex) {
    const h = normAccent(hex).slice(1)
    return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16)]
  }
  function rgbToHsl(r, g, b) {
    r /= 255; g /= 255; b /= 255
    const max = Math.max(r, g, b)
    const min = Math.min(r, g, b)
    const l = (max + min) / 2
    let h = 0
    let sat = 0
    if (max !== min) {
      const d = max - min
      sat = l > 0.5 ? d / (2 - max - min) : d / (max + min)
      if (max === r) h = ((g - b) / d + (g < b ? 6 : 0))
      else if (max === g) h = ((b - r) / d + 2)
      else h = ((r - g) / d + 4)
      h /= 6
    }
    return [h * 360, sat * 100, l * 100]
  }
  function hslToHex(h, sat, l) {
    h = ((h % 360) + 360) % 360 / 360
    sat = Math.max(0, Math.min(100, sat)) / 100
    l = Math.max(0, Math.min(100, l)) / 100
    const q = l < 0.5 ? l * (1 + sat) : l + sat - l * sat
    const p = 2 * l - q
    const f = (t) => {
      if (t < 0) t += 1
      if (t > 1) t -= 1
      if (t < 1 / 6) return p + (q - p) * 6 * t
      if (t < 1 / 2) return q
      if (t < 2 / 3) return p + (q - p) * (2 / 3 - t) * 6
      return p
    }
    const toHex = (v) => Math.round(Math.max(0, Math.min(255, v * 255))).toString(16).padStart(2, '0')
    return '#' + toHex(f(h + 1 / 3)) + toHex(f(h)) + toHex(f(h - 1 / 3))
  }

  // 把「界面颜色」写入 CSS 变量：主色 + 邻近渐变副色 + 柔和高亮字色
  function applyAccent() {
    const hex = normAccent(state.settings.accent)
    const rgb = hexToRgb(hex)
    const hsl = rgbToHsl(rgb[0], rgb[1], rgb[2])
    const second = hslToHex((hsl[0] + 34) % 360, Math.max(58, Math.min(100, hsl[1] * 1.04 + 6)), Math.min(68, hsl[2] + 8))
    const rgb2 = hexToRgb(second)
    const soft = hslToHex(hsl[0], Math.max(70, Math.min(100, hsl[1])), 86)
    const st = document.documentElement.style
    st.setProperty('--accent', hex)
    st.setProperty('--accent-rgb', rgb.join(','))
    st.setProperty('--accent-rgb-s', rgb.join(' '))
    st.setProperty('--accent-2', second)
    st.setProperty('--accent-2-rgb', rgb2.join(','))
    st.setProperty('--accent-2-rgb-s', rgb2.join(' '))
    st.setProperty('--accent-soft', soft)
    st.setProperty('--tint', hex)
  }

  function applyAppearance() {
    const s = state.settings
    const app = $('app')
    document.documentElement.style.setProperty('--glass-blur', Math.max(8, Math.min(48, Number(s.glassBlur) || 28)) + 'px')
    const clear = Math.max(30, Math.min(100, Number(s.glassClear) || 72)) / 100
    document.documentElement.style.setProperty('--glass-clear', clear.toFixed(2))
    app.dataset.glass = GLASS_STYLES.includes(s.glassStyle) ? s.glassStyle : 'liquid'
    // 「歌词页材质」同时控制软件内全部歌词文字（歌词页 / 卡片实时歌词）的文字材质效果
    app.dataset.ltext = GLASS_STYLES.includes(s.lyricsGlass) ? s.lyricsGlass : 'liquid'
    const lv = $('lyricsView')
    if (lv) lv.dataset.lg = GLASS_STYLES.includes(s.lyricsGlass) ? s.lyricsGlass : 'liquid'
    app.classList.toggle('no-ambient', !s.ambient)
    app.classList.toggle('on-feed', state.view === 'feed')
    applyOrientation(false)
    applyAccent()
    audio.volume = Math.max(0, Math.min(1, Number(s.volume)))
    updateAmbient(performance.now())
    pushLyricsStyle(false)
  }

  function syncAccentUI() {
    const hex = normAccent(state.settings.accent)
    const pick = $('accentPick')
    if (pick) pick.value = hex
    const sw = $('accentSwatches')
    if (sw) sw.querySelectorAll('.swatch').forEach((b) => b.classList.toggle('active', String(b.dataset.color).toLowerCase() === hex))
  }

  function setAccent(color, announce) {
    const hex = normAccent(color)
    if (hex === normAccent(state.settings.accent)) return
    state.settings.accent = hex
    saveSettings()
    flushSettingsNow(false)
    applyAppearance()
    syncAccentUI()
    if (announce) toast('界面颜色已更新')
  }

  function setGlassStyle(style) {
    if (!GLASS_STYLES.includes(style)) return
    if (state.settings.glassStyle === style) return
    state.settings.glassStyle = style
    saveSettings()
    flushSettingsNow(false)
    applyAppearance()
    syncSettingsUI()
    toast('玻璃材质：' + (GLASS_LABELS[style] || style))
  }

  function syncQueueModeUI() {
    const set = (segId, mode) => {
      const seg = $(segId)
      if (!seg) return
      seg.querySelectorAll('.seg-btn').forEach((b) => b.classList.toggle('active', b.dataset.mode === mode))
    }
    set('favModeSeg', state.settings.favMode)
    set('plModeSeg', state.settings.plMode)
  }

  function syncSettingsUI() {
    const s = state.settings
    syncQueueModeUI()
    syncAccentUI()
    const glassSeg = $('glassStyleSeg')
    if (glassSeg) glassSeg.querySelectorAll('.seg-btn').forEach((b) => b.classList.toggle('active', b.dataset.glass === (s.glassStyle || 'liquid')))
    const vol = $('volume')
    if (vol) {
      vol.value = s.volume
      paintRange(vol)
      $('volumeVal').textContent = Math.round(s.volume * 100) + '%'
    }
    const qs = $('qualitySel')
    if (qs) qs.value = s.quality

    const dl = $('desktopLyricsSw')
    if (dl) {
      dl.checked = !!s.desktopLyrics
      dl.disabled = !state.desktopAvailable
    }
    const ds = $('desktopSize')
    if (ds) {
      ds.value = s.desktopSize
      paintRange(ds)
      $('desktopSizeVal').textContent = Math.round(s.desktopSize) + 'px'
      ds.disabled = !s.desktopLyrics
    }
    const dk = $('desktopLockSw')
    if (dk) {
      dk.checked = !!s.desktopLock
      dk.disabled = !state.desktopAvailable || !s.desktopLyrics || !state.desktopOpen
    }
    const dsw = $('desktopColorSwatches')
    if (dsw) {
      const hex = normHex(s.desktopColor, '#ffffff')
      dsw.querySelectorAll('.swatch').forEach((b) => b.classList.toggle('active', String(b.dataset.color).toLowerCase() === hex))
      const pick = $('desktopColorPick')
      if (pick) pick.value = hex
    }
    const dop = $('desktopOpacity')
    if (dop) {
      dop.value = s.desktopOpacity
      paintRange(dop)
      const dv = $('desktopOpacityVal')
      if (dv) dv.textContent = Math.round(s.desktopOpacity) + '%'
    }
    populateFontSelect()
    const dgs = $('desktopGlassSeg')
    if (dgs) dgs.querySelectorAll('.seg-btn').forEach((b) => b.classList.toggle('active', b.dataset.dglass === (s.desktopGlass || 'liquid')))
    const lgs = $('lyricsGlassSeg')
    if (lgs) lgs.querySelectorAll('.seg-btn').forEach((b) => b.classList.toggle('active', b.dataset.lglass === (s.lyricsGlass || 'liquid')))
    const note = $('desktopNote')
    if (note) {
      note.textContent = state.desktopAvailable
        ? '独立的置顶悬浮窗（完全透明、无背景框），位置、开关、锁定、颜色 / 字号 / 透明度 / 字体与材质全部自动保存，重启软件后原样恢复。歌词材质（透明 / 模糊 / 亚克力 / 透光 / 液态玻璃）只作用在歌词文字本身。默认停靠屏幕底部居中；未锁定时可按住拖动；锁定后鼠标可穿透歌词操作桌面，可在本页解锁。'
        : '桌面歌词仅在安装版桌面客户端可用（浏览器访问时不可用）；软件内歌词页仍然可用，点迷你播放器的「词」或卡片唱片即可打开。'
    }

    const lo = $('lyricOffset')
    if (lo) {
      lo.value = s.lyricOffset
      paintRange(lo)
      const v = Number(s.lyricOffset) || 0
      $('lyricOffsetVal').textContent = (v >= 0 ? '+' : '') + v.toFixed(2) + 's'
    }
    const gb = $('glassBlur')
    if (gb) {
      gb.value = s.glassBlur
      paintRange(gb)
      $('glassBlurVal').textContent = Math.round(s.glassBlur) + 'px'
    }
    const gc = $('glassClear')
    if (gc) {
      gc.value = s.glassClear
      paintRange(gc)
      $('glassClearVal').textContent = Math.round(s.glassClear) + '%'
    }
    const amb = $('ambientSw')
    if (amb) amb.checked = !!s.ambient
    applyAppearance()
  }

  async function loadAudioDevices() {
    const sel = $('outDevice')
    let data = { ok: false, devices: [] }
    try { data = await (await fetch('/api/audio-devices')).json() } catch (e) { /* 忽略 */ }
    const saved = state.settings.outDevice || '__default__'
    const devices = data.devices || []
    const opts = ['<option value="__default__">跟随系统默认</option>']
    let foundSaved = saved === '__default__'
    devices.forEach((d) => {
      if (d.name === saved) foundSaved = true
      const label = d.name + (d.is_default ? '（系统默认）' : '')
      opts.push('<option value="' + escapeHTML(d.name) + '">' + escapeHTML(label) + '</option>')
    })
    if (!foundSaved) opts.push('<option value="' + escapeHTML(saved) + '">' + escapeHTML(saved) + '（未连接）</option>')
    if (!devices.length) opts.push('<option value="" disabled>未检测到输出设备</option>')
    sel.innerHTML = opts.join('')
    sel.value = saved
    return { data: data, foundSaved: foundSaved }
  }

  const SOURCE_NAMES = { wy: '网易云', tx: 'QQ音乐', kw: '酷我', kg: '酷狗', mg: '咪咕' }
  function renderSourceInfo(custom, declared) {
    const st = $('sourceState')
    st.textContent = custom ? '自定义脚本' : '内置 · qiu music 源'
    st.classList.toggle('custom', !!custom)
    $('sourceReset').disabled = !custom
    const chips = $('sourceChips')
    const list = declared || []
    chips.innerHTML = list.length
      ? list.map((s) => '<span class="src-chip">' + escapeHTML(SOURCE_NAMES[s] || s) + ' · ' + escapeHTML(s) + '</span>').join('')
      : '<span class="section-note" style="margin:0">未声明任何音源</span>'
  }

  async function refreshSourceInfo() {
    try {
      const d = await (await fetch('/api/source')).json()
      if (d.ok) renderSourceInfo(d.custom, d.declared)
    } catch (e) { /* 忽略 */ }
  }

  // 打开设置：先只做本地 UI 同步（不触发布局动画/整屏重绘），网络读取延后到面板绘制完成之后
  function openSettings() {
    $('settingsSheet').classList.add('show')
    syncSettingsUI()
    const later = () => { refreshSourceInfo(); syncDesktopState() }
    if (window.requestIdleCallback) requestIdleCallback(later, { timeout: 300 })
    else setTimeout(later, 60)
  }
  function closeSettings() {
    $('settingsSheet').classList.remove('show')
  }

  function initSettingsBindings() {
    $('settingsBtn').addEventListener('click', openSettings)
    const ob = $('orientBtn')
    if (ob) ob.addEventListener('click', toggleOrientation)
    $('settingsClose').addEventListener('click', closeSettings)
    $('settingsSheet').addEventListener('click', (e) => {
      if (e.target === $('settingsSheet')) closeSettings()
    })

    $('volume').addEventListener('input', (e) => {
      state.settings.volume = Number(e.target.value)
      audio.volume = state.settings.volume
      $('volumeVal').textContent = Math.round(state.settings.volume * 100) + '%'
      paintRange(e.target)
      saveSettings()
    })

    $('qualitySel').addEventListener('change', (e) => {
      state.settings.quality = e.target.value
      saveSettings()
      const label = e.target.options[e.target.selectedIndex].textContent
      toast('播放音质已设为 ' + label + '，新取链的歌曲生效')
    })

    $('outDevice').addEventListener('change', async (e) => {
      const val = e.target.value
      if (!val) return
      state.settings.outDevice = val
      saveSettings()
      toast(val === '__default__' ? '正在切回系统默认输出…' : '正在切换输出设备…')
      const res = await applyOutputDevice(val)
      if (!res.ok) {
        state.settings.outDevice = '__default__'
        saveSettings()
        await loadAudioDevices()
        syncSettingsUI()
        toast('切换失败：' + (res.error || '设备不可用'))
      } else {
        toast(val === '__default__' ? '已跟随系统默认输出' : '输出已切换到：' + val)
      }
    })

    $('desktopLyricsSw').addEventListener('change', (e) => setDesktopLyrics(e.target.checked))

    $('desktopSize').addEventListener('input', (e) => {
      state.settings.desktopSize = Math.max(18, Math.min(52, Number(e.target.value) || 30))
      $('desktopSizeVal').textContent = state.settings.desktopSize + 'px'
      paintRange(e.target)
      saveSettings()
      pushLyricsStyle(false)
      if (state.desktopOpen) pushDesktopState(true)
    })

    $('desktopLockSw').addEventListener('change', (e) => setDesktopLock(e.target.checked))

    const dsw = $('desktopColorSwatches')
    if (dsw) {
      dsw.addEventListener('click', (e) => {
        const btn = e.target.closest('.swatch')
        if (btn) setDesktopColor(btn.dataset.color)
      })
    }
    const dpick = $('desktopColorPick')
    if (dpick) {
      dpick.addEventListener('input', (e) => setDesktopColor(e.target.value, true))
      dpick.addEventListener('change', (e) => setDesktopColor(e.target.value))
    }
    const dop = $('desktopOpacity')
    if (dop) {
      dop.addEventListener('input', (e) => {
        state.settings.desktopOpacity = Math.max(30, Math.min(100, Number(e.target.value) || 100))
        $('desktopOpacityVal').textContent = Math.round(state.settings.desktopOpacity) + '%'
        paintRange(e.target)
        saveSettings()
        pushLyricsStyle(false)
      })
    }
    const dfSel = $('desktopFontSel')
    if (dfSel) {
      dfSel.addEventListener('change', (e) => {
        const id = e.target.value
        const f = (state.lyricsFonts || []).find((x) => x.id === id)
        state.settings.desktopFont = id
        state.settings.desktopFontName = f ? f.name : ''
        saveSettings()
        const del = $('fontDeleteBtn')
        if (del) del.disabled = !id
        pushLyricsStyle(true)
        toast(id ? '桌面歌词字体：' + (f ? f.name : id) : '桌面歌词字体：系统默认')
      })
    }
    const fImport = $('fontImportBtn')
    if (fImport) fImport.addEventListener('click', () => { const fi = $('fontFile'); if (fi) fi.click() })
    const fFile = $('fontFile')
    if (fFile) {
      fFile.addEventListener('change', (e) => {
        const f = e.target.files && e.target.files[0]
        e.target.value = ''
        if (f) importFontFile(f)
      })
    }
    const fDel = $('fontDeleteBtn')
    if (fDel) fDel.addEventListener('click', deleteCurrentFont)

    const dgs = $('desktopGlassSeg')
    if (dgs) {
      dgs.addEventListener('click', (e) => {
        const btn = e.target.closest('.seg-btn')
        if (!btn) return
        const v = btn.dataset.dglass
        if (!DESKTOP_GLASS_STYLES.includes(v) || state.settings.desktopGlass === v) return
        state.settings.desktopGlass = v
        saveSettings()
        flushSettingsNow(false)
        syncSettingsUI()
        pushLyricsStyle(true)
        toast('桌面歌词文字材质：' + (DESKTOP_GLASS_LABELS[v] || v))
      })
    }
    const lgs = $('lyricsGlassSeg')
    if (lgs) {
      lgs.addEventListener('click', (e) => {
        const btn = e.target.closest('.seg-btn')
        if (!btn) return
        const v = btn.dataset.lglass
        if (!GLASS_STYLES.includes(v) || state.settings.lyricsGlass === v) return
        state.settings.lyricsGlass = v
        saveSettings()
        flushSettingsNow(false)
        applyAppearance()
        syncSettingsUI()
        toast('软件内歌词文字材质：' + (GLASS_LABELS[v] || v))
      })
    }

    $('lyricOffset').addEventListener('input', (e) => {
      state.settings.lyricOffset = Number(e.target.value)
      const v = state.settings.lyricOffset
      $('lyricOffsetVal').textContent = (v >= 0 ? '+' : '') + v.toFixed(2) + 's'
      paintRange(e.target)
      saveSettings()
      if (state.desktopOpen) pushDesktopState(true)
    })

    $('glassBlur').addEventListener('input', (e) => {
      state.settings.glassBlur = Number(e.target.value)
      $('glassBlurVal').textContent = Math.round(state.settings.glassBlur) + 'px'
      paintRange(e.target)
      applyAppearance()
      saveSettings()
    })

    $('glassClear').addEventListener('input', (e) => {
      state.settings.glassClear = Math.max(30, Math.min(100, Number(e.target.value) || 72))
      $('glassClearVal').textContent = Math.round(state.settings.glassClear) + '%'
      paintRange(e.target)
      applyAppearance()
      saveSettings()
    })

    $('ambientSw').addEventListener('change', (e) => {
      state.settings.ambient = e.target.checked
      applyAppearance()
      saveSettings()
      ensurePump()
    })

    const swatches = $('accentSwatches')
    if (swatches) {
      swatches.addEventListener('click', (e) => {
        const btn = e.target.closest('.swatch')
        if (btn) setAccent(btn.dataset.color, false)
      })
    }
    const accentPick = $('accentPick')
    if (accentPick) {
      accentPick.addEventListener('input', (e) => setAccent(e.target.value, false))
      accentPick.addEventListener('change', (e) => {
        setAccent(e.target.value, false)
        toast('界面颜色已更新')
      })
    }
    const glassSeg = $('glassStyleSeg')
    if (glassSeg) {
      glassSeg.addEventListener('click', (e) => {
        const btn = e.target.closest('.seg-btn')
        if (btn) setGlassStyle(btn.dataset.glass)
      })
    }

    $('sourceSave').addEventListener('click', async () => {
      const script = $('sourceScript').value
      if (!script.trim()) { toast('请先粘贴音源脚本'); return }
      const btn = $('sourceSave')
      btn.disabled = true
      btn.textContent = '校验并保存中…'
      try {
        const res = await fetch('/api/source', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ script: script })
        })
        const d = await res.json()
        if (!d.ok) {
          toast(d.error || '脚本无效')
        } else {
          renderSourceInfo(d.custom, d.declared)
          toast(d.message || '自定义音源已启用')
        }
      } catch (e) {
        toast('保存失败：' + e.message)
      } finally {
        btn.disabled = false
        btn.textContent = '保存并启用'
      }
    })

    $('sourceReset').addEventListener('click', async () => {
      try {
        const res = await fetch('/api/source', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ reset: true })
        })
        const d = await res.json()
        if (!d.ok) { toast(d.error || '恢复失败'); return }
        renderSourceInfo(d.custom, d.declared)
        $('sourceScript').value = ''
        toast(d.message || '已恢复内置音源')
      } catch (e) {
        toast('恢复失败：' + e.message)
      }
    })
  }

  // ========================================================================
  // 无边框窗口控制（桌面版）：顶栏即拖拽区，右上角最小化 / 关闭
  // ========================================================================
  function initWindowControls() {
    let win = null
    try {
      const T = window.__TAURI__
      if (T && T.window && typeof T.window.getCurrentWindow === 'function') {
        win = T.window.getCurrentWindow()
      }
    } catch (e) { /* 非桌面环境 */ }
    if (!win) return
    const box = $('winBtns')
    if (!box) return
    box.style.display = 'flex'
    $('winMin').addEventListener('click', () => { try { win.minimize() } catch (e) { /* 忽略 */ } })
    $('winClose').addEventListener('click', () => {
      try {
        flushSettingsNow(true)
        finishListen('exit', true)
      } catch (e) { /* 忽略 */ }
      try { win.close() } catch (e) { /* 忽略 */ }
    })
  }

  // ========================================================================
  // 启动
  // ========================================================================
  // 退出 / 切到后台时立即把未落盘的设置写回后端文件，并上报当前歌曲的收听行为
  window.addEventListener('pagehide', () => { flushSettingsNow(true); finishListen('exit', true) })
  window.addEventListener('beforeunload', () => { flushSettingsNow(true); finishListen('exit', true) })
  // 离散修改（滑块松手 / 开关 / 下拉选择）立即落盘，避免窗口后台节流延迟
  document.addEventListener('change', () => flushSettingsNow(false))
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'hidden') flushSettingsNow(false)
  })

  async function init() {
    // 先恢复设置：优先后端 settings.json（永久保留，重启不丢），无则用本地存储并写回文件
    await hydrateSettings()
    saveSettings() // 落盘一次设置（含旧版本外观迁移结果），避免下次启动重复迁移
    initSettingsBindings()
    initPlaylistBindings()
    initModals()
    initWindowControls()
    await loadLyricsFonts(true)
    syncSettingsUI()
    applyOrientation(true)
    placeTabMorph(false)
    window.addEventListener('resize', () => placeTabMorph(false))
    pushLyricsStyle(true)
    refreshFavorites()
    loadFeed()
    startTicker() // 启动 120Hz 动画泵（加载转圈 / 氛围光斑 / 播放时自动驱动）
    refreshSourceInfo()

    // 输出设备：加载列表并恢复上次选择
    const dev = await loadAudioDevices()
    const saved = state.settings.outDevice
    if (saved && saved !== '__default__') {
      const res = await applyOutputDevice(saved)
      if (!res.ok) {
        state.settings.outDevice = '__default__'
        saveSettings()
        await loadAudioDevices()
        syncSettingsUI()
        toast(dev.foundSaved ? '输出设备初始化失败，已跟随系统默认' : '原输出设备未连接，已跟随系统默认')
      }
    } else {
      state.settings.outDevice = '__default__'
    }

    // 桌面歌词：探测桌面端能力并恢复上次开关
    await syncDesktopState()
    if (state.settings.desktopLyrics && state.desktopAvailable) {
      await setDesktopLyrics(true)
    }
    setInterval(syncDesktopState, 1500)
  }

  init()
})()
