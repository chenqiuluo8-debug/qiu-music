/**
 * @name Melody 内置源
 * @description 洛雪标准格式音源脚本，提供 musicUrl 取链能力
 * @version 1.1.0
 * @author WorkBuddy
 * @homepage https://music.gdstudio.xyz
 *
 * 这是一个完全符合洛雪音乐「自定义源脚本」协议的文件：
 *  - 通过 globalThis.lx 与宿主交互
 *  - on(EVENT_NAMES.request, handler) 注册请求处理
 *  - send(EVENT_NAMES.inited, {...}) 声明支持的源
 *  - 仅实现 musicUrl（洛雪协议规定在线源只支持 musicUrl）
 *
 * 取链策略：网易云曲目先用官方播放地址接口（不占第三方额度），版权曲目再走
 * GD Studio 公开接口兜底；其它音源直接走 GD Studio。音质降级由宿主统一处理。
 *
 * 你可以把它替换成任意洛雪社区音源脚本，只要提供 musicUrl 即可。
 */

const { EVENT_NAMES, request, on, send } = globalThis.lx

const API = 'https://music-api.gdstudio.xyz/api.php'
const NE_API = 'https://music.163.com/api/song/enhance/player/url'
const QUALITY = { '128k': 128, '320k': 320, flac: 740, flac24bit: 999 }
const NE_BR = { 128: 128000, 320: 320000, 740: 999000, 999: 1999000 }

function http(url) {
  return new Promise(function (resolve, reject) {
    request(url, { method: 'GET' }, function (err, resp) {
      if (err) return reject(new Error(String(err)))
      resolve(resp.body)
    })
  }).then(function (body) {
    return typeof body === 'string' ? JSON.parse(body) : body
  })
}

function normalize(s) {
  return String(s == null ? '' : s).toLowerCase().replace(/\s+/g, '')
}

function apiSource(src) {
  const s = String(src || 'netease')
  // 洛雪源名与 GD Studio 源名各自映射到同一平台
  if (s === 'wy' || s === 'netease') return 'netease'
  if (s === 'kw' || s === 'kuwo') return 'kuwo'
  if (s === 'tx' || s === 'tencent') return 'tencent'
  if (s === 'kg' || s === 'kugou') return 'kugou'
  if (s === 'mg' || s === 'migu') return 'migu'
  return s
}

function score(item, name, singer) {
  const n1 = normalize(item.name)
  const n2 = normalize(name)
  const sc = n1 === n2 ? 50 : (n1.indexOf(n2) >= 0 || n2.indexOf(n1) >= 0) ? 35 : 10
  const artist = (item.artist || []).join('、')
  const a1 = normalize(artist)
  const a2 = normalize(singer)
  if (a2 && a1.indexOf(a2) >= 0) return sc + 40
  return sc + (a2 ? 5 : 0)
}

function searchTrack(name, singer, source) {
  const kw = (name + ' ' + (singer || '')).trim()
  const url = API + '?types=search&source=' + encodeURIComponent(apiSource(source)) +
    '&name=' + encodeURIComponent(kw) + '&count=10'
  return http(url).then(function (list) {
    if (!Array.isArray(list) || !list.length) throw new Error('搜索无结果')
    let best = list[0]
    let bestScore = -1
    for (let i = 0; i < list.length; i++) {
      const s = score(list[i], name, singer)
      if (s > bestScore) { bestScore = s; best = list[i] }
    }
    return best
  })
}

// 主通道：GD Studio（曲库更全，部分版权曲目也能取到地址）
function getGdUrl(track, br) {
  const url = API + '?types=url&source=' + encodeURIComponent(apiSource(track.source)) +
    '&id=' + encodeURIComponent(track.id) + '&br=' + br
  return http(url).then(function (data) {
    if (data && data.url) return data.url
    throw new Error('取链为空')
  })
}

// 备用通道：网易云官方接口（不占第三方额度，免费曲目可直接播放）
function getDirectUrl(track, br) {
  const src = apiSource(track.source)
  if (src !== 'netease') return Promise.reject(new Error('该音源不支持直连'))
  const url = NE_API + '?ids=%5B' + encodeURIComponent(track.id) + '%5D&br=' + (NE_BR[br] || 320000)
  return http(url).then(function (data) {
    const item = data && data.data && data.data[0]
    if (item && item.url) return item.url
    throw new Error('网易云取链为空')
  })
}

function musicUrl(musicInfo, type) {
  const source = musicInfo.source || 'netease'
  const requested = QUALITY[type] || 320

  // 如果客户端已给出曲目 id（来自搜索结果），直接取链；否则先按歌名搜索
  let trackPromise
  if (musicInfo.songmid || musicInfo.id) {
    trackPromise = Promise.resolve({
      id: musicInfo.songmid || musicInfo.id,
      source: source,
      name: musicInfo.name,
      artist: Array.isArray(musicInfo.singer) ? musicInfo.singer : [musicInfo.singer]
    })
  } else {
    trackPromise = searchTrack(musicInfo.name, musicInfo.singer, source)
  }

  return trackPromise.then(function (track) {
    // 先用不占额度的网易云官方接口；版权曲目再走 GD Studio 兜底
    return getDirectUrl(track, requested).catch(function () {
      return getGdUrl(track, requested)
    })
  })
}

on(EVENT_NAMES.request, function (data) {
  if (data.action !== 'musicUrl') {
    return Promise.reject(new Error('不支持的 action: ' + data.action))
  }
  return musicUrl(data.info.musicInfo, data.info.type)
})

const qualities = ['128k', '320k', 'flac', 'flac24bit']
const names = { wy: '网易云', kw: '酷我', tx: 'QQ音乐', kg: '酷狗', mg: '咪咕' }
const sources = {}
for (const key of ['wy', 'kw', 'tx', 'kg', 'mg']) {
  sources[key] = { name: names[key], type: 'music', actions: ['musicUrl'], qualitys: qualities }
}

send(EVENT_NAMES.inited, { sources: sources, openDevTools: false })
