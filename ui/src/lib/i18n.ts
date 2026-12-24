import { computed, ref } from 'vue'

export type Locale = 'zh-CN' | 'en'

const STORAGE_KEY = 'pinedrop-locale'

const messages = {
  'zh-CN': {
    appTitle: 'PineDrop — 局域网直连快传',
    lanOnly: '仅局域网直连',
    toggleThemeDark: '切换深色',
    toggleThemeLight: '切换浅色',
    toggleLang: 'Switch to English',
    settings: '设置',
    searchPlaceholder: '搜索设备、IP 或指纹…',
    pairedDevices: '已配对设备',
    discoveredDevices: '局域网新发现',
    pair: '配对',
    refreshPeers: '刷新局域网设备',
    pending: '待确认',
    offline: '离线',
    noDevicesMatch: '未匹配到局域网设备',
    fingerprint: '指纹',
    runtimeNative: '原生',
    runtimePreview: '预览',

    emptyTitle: '选择一台局域网设备开始通信',
    emptyDesc: '支持 Windows 与 macOS 直连聊天和文件/文件夹传输，首次连接需完成 6 位校验码配对。',
    pairedTrusted: '已配对信任',
    unpaired: '未配对',
    lanDirectOnline: '局域网直连在线',
    initiatePair: '发起配对',
    unpair: '解除配对',
    transfersBtn: '传输',
    unpairedBanner: '该设备尚未与本机配对。为防陌生人误传，请核对 6 位安全校验码后再传输文件。',
    pairNow: '立即配对',
    itemsCount: '{n} 项',
    composerPlaceholder: '输入消息，Enter 发送，支持 Ctrl+V 粘贴截图，或直接拖入文件/文件夹…',
    sendFile: '发送文件',
    sendFolder: '发送文件夹',
    directHint: '局域网 QUIC 直传 · BLAKE3 校验',
    send: '发送',
    dropTitle: '松开立即发送给 {name}',
    dropDesc: '支持大文件与多文件流式传输，内存占用恒定',
    imagePreviewAlt: '图片预览',
    sentScreenshot: '发送截图：{name}',
    startDirectTransfer: '发起局域网直传：{name}',
    multiFileLabel: '{name} 等 {n} 个文件',
    defaultPeerName: '局域网设备',

    transferQueue: '传输队列',
    clearCompleted: '清空已完成',
    collapsePanel: '收起面板',
    noTransfers: '暂无传输任务',
    cancel: '取消',
    reject: '拒绝',
    accept: '接收',
    saveDirLabel: '保存目录：',
    defaultSaveDir: '默认下载目录',
    openDownloadDir: '打开下载目录',
    statusTransferring: '传输中',
    statusCompleted: '已完成',
    statusPending: '待确认',
    statusCancelled: '已取消',
    statusFailed: '失败',

    pairTitle: '局域网配对校验',
    pairSubtitle: '与 {name} 建立信任',
    pairDesc: '请确认双方屏幕显示的 6 位安全校验码完全一致，以防局域网中间人伪造身份：',
    pairNote: '信任后将保存到本地 SQLite，后续聊天与传文件免重复验证，可随时解除配对。',
    trustAndPair: '核对一致并信任',

    settingsTitle: '本机设置',
    languageLabel: '界面语言',
    nicknameLabel: '设备显示昵称',
    downloadDirLabel: '文件保存目录',
    downloadDirPlaceholder: '选择或输入保存目录…',
    browse: '浏览',
    migrateCheckboxTitle: '同时迁移旧目录中的已接收文件',
    migrateCheckboxDesc: '同盘瞬间移动，跨盘复制后删除原文件；同名文件自动编号避免覆盖。',
    notifySectionTitle: '系统通知与提示音',
    testNotifyBtn: '试听/测试',
    testingNotifyBtn: '测试中…',
    notifyToggleTitle: '系统消息通知',
    notifyToggleDesc: '窗口未聚焦或收到配对/文件时弹窗提醒',
    soundToggleTitle: '消息与传输提示音',
    soundToggleDesc: '新消息、配对请求与文件传输完成提示',
    autoAcceptTitle: '自动接收已配对设备文件',
    autoAcceptDesc: '关闭时每次传文件都会弹窗确认',
    relayTitle: '服务器中转（跨网段）',
    relayReservedBadge: '已预留 · 暂未启用',
    relayDescBefore: '当前版本固定为 ',
    relayDescMid: ' 模式，所有聊天与文件仅在本地局域网直连传输。底层 ',
    relayDescAfter: ' 接口已预留，后续填入自建 iroh-relay 地址即可启用跨网段中转。',
    testSentNative: '已触发系统通知与提示音，请查看系统通知中心。',
    testSentPreview: '已播放提示音（浏览器预览模式不弹出系统通知）。',
    migratedSummary: '保存目录已更新，已迁移 {files} 个文件（{bytes}）{skipped}',
    migratedSkipped: '，跳过 {n} 项',
    close: '关闭',
    saving: '正在保存/迁移…',
    saveAndMigrate: '保存并迁移',
    save: '保存',

    toolsTitle: '局域网工具箱',
    tabQrDrop: '手机扫码快传',
    tabBroadcast: '群发广播',
    tabManualConnect: '手动直连',
    qrStartBtn: '开启手机扫码服务',
    qrStopBtn: '关闭服务',
    qrDesc: '用手机相机/微信扫描下方二维码，无需安装 App 即可互传照片和文件到本机保存目录。',
    qrIpLabel: '本机网卡 / IP',
    qrIpRecommended: '推荐',
    qrIpVirtual: '虚拟',
    qrIpRefresh: '刷新本机 IP',
    qrIpVirtualHint: '当前选中的可能是虚拟/VPN 网卡，手机可能无法访问，建议切换为 192.168.x.x 等局域网 IP。',
    qrIpEmpty: '未检测到可用局域网 IP',
    copyBtn: '复制',
    copied: '已复制',
    broadcastSelectPeers: '选择接收设备（已配对且在线）',
    broadcastPlaceholder: '输入要群发的通知或消息…',
    broadcastSendBtn: '一键群发',
    broadcastSentOk: '已向 {n} 台设备发送',
    broadcastEmpty: '暂无在线的已配对设备',
    manualMyUri: '本机直连地址（可发给对方）',
    manualTargetLabel: '对方 IP 或 endpoint_id@ip:port',
    manualTargetPlaceholder: '例如 192.168.1.24 或 id@192.168.1.24:50066',
    manualNickPlaceholder: '备注昵称（可选）',
    manualConnectBtn: '连接 / 探测',
    manualSentOk: '已发送探测或添加设备：{res}',
    searchChat: '搜索消息',
    searchChatPlaceholder: '输入关键词搜当前会话…',
    exportChat: '导出记录',
    clearChat: '清空记录',
    confirmClearChat: '确认清空当前会话的所有本地记录？',
    pause: '暂停',
    resume: '继续',
    openFile: '打开文件',
    revealFile: '定位文件',
    statusPaused: '已暂停',
    autostartTitle: '开机自动启动',
    autostartDesc: '登录系统后自动启动 PineDrop',
    startMinimizedTitle: '启动时隐藏到系统托盘',
    startMinimizedDesc: '适合常驻后台接收消息与文件',
    bwLimitLabel: '发送限速（MiB/s，0 为不限速）',
    relayModeLabel: '中转模式',
    relayModeLanOnly: '仅局域网（LanOnly）',
    relayModeHybrid: '直连优先 + 中转兜底（Hybrid）',
    relayModeRelayOnly: '强制中转（RelayOnly）',
    relayUrlLabel: '自建 iroh-relay 地址',
    relayRestartHint: '中转模式修改将在下次重启客户端后生效，详见 deploy/README.md。',
  },
  en: {
    appTitle: 'PineDrop — LAN Direct Transfer',
    lanOnly: 'LAN direct only',
    toggleThemeDark: 'Switch to dark mode',
    toggleThemeLight: 'Switch to light mode',
    toggleLang: '切换为中文',
    settings: 'Settings',
    searchPlaceholder: 'Search device, IP, or fingerprint…',
    pairedDevices: 'Paired devices',
    discoveredDevices: 'Discovered on LAN',
    pair: 'Pair',
    refreshPeers: 'Refresh LAN devices',
    pending: 'Pending',
    offline: 'Offline',
    noDevicesMatch: 'No LAN devices found',
    fingerprint: 'ID',
    runtimeNative: 'Native',
    runtimePreview: 'Preview',

    emptyTitle: 'Select a LAN device to start',
    emptyDesc:
      'Direct chat and file/folder transfer between Windows and macOS. First connection uses a 6-digit SAS pairing check.',
    pairedTrusted: 'Paired & trusted',
    unpaired: 'Unpaired',
    lanDirectOnline: 'Direct LAN online',
    initiatePair: 'Pair now',
    unpair: 'Unpair',
    transfersBtn: 'Transfers',
    unpairedBanner:
      'This device is not paired yet. Verify the 6-digit safety code before transferring files.',
    pairNow: 'Pair now',
    itemsCount: '{n} items',
    composerPlaceholder:
      'Type a message, Enter to send, Ctrl+V to paste a screenshot, or drop files/folders…',
    sendFile: 'Send file',
    sendFolder: 'Send folder',
    directHint: 'LAN QUIC direct · BLAKE3 verified',
    send: 'Send',
    dropTitle: 'Drop to send to {name}',
    dropDesc: 'Streaming large files & folders with constant memory usage',
    imagePreviewAlt: 'Image preview',
    sentScreenshot: 'Sent screenshot: {name}',
    startDirectTransfer: 'Started LAN transfer: {name}',
    multiFileLabel: '{name} + {n} files',
    defaultPeerName: 'LAN Device',

    transferQueue: 'Transfers',
    clearCompleted: 'Clear completed',
    collapsePanel: 'Collapse panel',
    noTransfers: 'No transfer tasks',
    cancel: 'Cancel',
    reject: 'Decline',
    accept: 'Accept',
    saveDirLabel: 'Save to: ',
    defaultSaveDir: 'Default Downloads',
    openDownloadDir: 'Open download folder',
    statusTransferring: 'Transferring',
    statusCompleted: 'Completed',
    statusPending: 'Awaiting',
    statusCancelled: 'Cancelled',
    statusFailed: 'Failed',

    pairTitle: 'LAN Pairing Check',
    pairSubtitle: 'Trust {name}',
    pairDesc:
      'Confirm both screens display the exact same 6-digit safety code to prevent MITM spoofing on your LAN:',
    pairNote:
      'Once trusted, the peer is saved to local SQLite for seamless messaging and transfers. You can unpair anytime.',
    trustAndPair: 'Codes match — Trust',

    settingsTitle: 'Preferences',
    languageLabel: 'Language',
    nicknameLabel: 'Device display name',
    downloadDirLabel: 'Download directory',
    downloadDirPlaceholder: 'Choose or type a folder path…',
    browse: 'Browse',
    migrateCheckboxTitle: 'Move existing received files to the new folder',
    migrateCheckboxDesc:
      'Instant rename on the same drive; copy then remove across drives. Collisions auto-rename safely.',
    notifySectionTitle: 'Notifications & Sound',
    testNotifyBtn: 'Test',
    testingNotifyBtn: 'Testing…',
    notifyToggleTitle: 'System notifications',
    notifyToggleDesc: 'Notify when unfocused or receiving pair/file requests',
    soundToggleTitle: 'Notification chimes',
    soundToggleDesc: 'Play subtle sounds for messages, pairing, and completed transfers',
    autoAcceptTitle: 'Auto-accept files from trusted peers',
    autoAcceptDesc: 'When off, every incoming transfer asks for confirmation',
    relayTitle: 'Relay server (cross-subnet)',
    relayReservedBadge: 'Reserved · Off',
    relayDescBefore: 'This build runs in ',
    relayDescMid: ' mode — all chats and files stay directly on your LAN. The underlying ',
    relayDescAfter: ' hook is reserved for future self-hosted iroh-relay servers.',
    testSentNative: 'Test notification and chime sent. Check your system notification center.',
    testSentPreview: 'Chime played (browser preview mode does not show OS notifications).',
    migratedSummary: 'Folder updated. Migrated {files} files ({bytes}){skipped}',
    migratedSkipped: ', skipped {n}',
    close: 'Close',
    saving: 'Saving / migrating…',
    saveAndMigrate: 'Save & migrate',
    save: 'Save',

    toolsTitle: 'LAN Toolbox',
    tabQrDrop: 'Phone QR Drop',
    tabBroadcast: 'Broadcast',
    tabManualConnect: 'Manual Connect',
    qrStartBtn: 'Start QR Server',
    qrStopBtn: 'Stop Server',
    qrDesc:
      'Scan this QR code with your phone camera to upload or download files right in the mobile browser — no app install needed.',
    qrIpLabel: 'Local interface / IP',
    qrIpRecommended: 'Recommended',
    qrIpVirtual: 'Virtual',
    qrIpRefresh: 'Refresh local IPs',
    qrIpVirtualHint:
      'This looks like a virtual/VPN adapter. Your phone may not reach it — pick a LAN IP like 192.168.x.x instead.',
    qrIpEmpty: 'No usable LAN IP detected',
    copyBtn: 'Copy',
    copied: 'Copied',
    broadcastSelectPeers: 'Select target devices (online & paired)',
    broadcastPlaceholder: 'Type a notice or message to broadcast…',
    broadcastSendBtn: 'Send to all',
    broadcastSentOk: 'Broadcast sent to {n} devices',
    broadcastEmpty: 'No online paired devices available',
    manualMyUri: 'My direct address (share with peer)',
    manualTargetLabel: 'Peer IP or endpoint_id@ip:port',
    manualTargetPlaceholder: 'e.g. 192.168.1.24 or id@192.168.1.24:50066',
    manualNickPlaceholder: 'Nickname hint (optional)',
    manualConnectBtn: 'Connect / Probe',
    manualSentOk: 'Probe sent or peer added: {res}',
    searchChat: 'Search chat',
    searchChatPlaceholder: 'Filter messages in this chat…',
    exportChat: 'Export chat',
    clearChat: 'Clear chat',
    confirmClearChat: 'Clear all local messages in this conversation?',
    pause: 'Pause',
    resume: 'Resume',
    openFile: 'Open file',
    revealFile: 'Reveal in folder',
    statusPaused: 'Paused',
    autostartTitle: 'Launch on startup',
    autostartDesc: 'Automatically start PineDrop when you sign in',
    startMinimizedTitle: 'Start minimized to tray',
    startMinimizedDesc: 'Stay quietly in the background to receive drops',
    bwLimitLabel: 'Upload speed limit (MiB/s, 0 = unlimited)',
    relayModeLabel: 'Relay mode',
    relayModeLanOnly: 'LAN only (LanOnly)',
    relayModeHybrid: 'Direct first + relay fallback (Hybrid)',
    relayModeRelayOnly: 'Force relay (RelayOnly)',
    relayUrlLabel: 'Self-hosted iroh-relay URL',
    relayRestartHint: 'Relay changes take effect after restarting PineDrop. See deploy/README.md.',
  },
} as const

export type MessageKey = keyof (typeof messages)['zh-CN']

function detectInitialLocale(): Locale {
  if (typeof window !== 'undefined') {
    const saved = window.localStorage.getItem(STORAGE_KEY)
    if (saved === 'zh-CN' || saved === 'en') {
      return saved
    }
    const nav = window.navigator.language.toLowerCase()
    if (nav.startsWith('en')) {
      return 'en'
    }
  }
  return 'zh-CN'
}

export const locale = ref<Locale>(detectInitialLocale())

export function setLocale(next: Locale) {
  locale.value = next
  if (typeof window !== 'undefined') {
    window.localStorage.setItem(STORAGE_KEY, next)
    document.documentElement.lang = next
    document.title = messages[next].appTitle
  }
}

export function toggleLocale() {
  setLocale(locale.value === 'zh-CN' ? 'en' : 'zh-CN')
}

export function t(key: MessageKey, params?: Record<string, string | number>): string {
  const dict = messages[locale.value] ?? messages['zh-CN']
  let text: string = dict[key]
  if (params) {
    for (const [k, v] of Object.entries(params)) {
      text = text.replaceAll(`{${k}}`, String(v))
    }
  }
  return text
}

export function useI18n() {
  return {
    locale: computed(() => locale.value),
    setLocale,
    toggleLocale,
    t,
  }
}
