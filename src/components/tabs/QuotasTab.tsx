import { useEffect, useRef, useState, type FormEvent } from 'react'
import {
  CalendarDays,
  ChevronDown,
  ChevronRight,
  History,
  Pencil,
  Plus,
  RefreshCw,
  ScanLine,
  Ticket,
  Trash2,
} from 'lucide-react'
import { useCountdownTick } from '../../hooks/useCountdownTick'
import { countdown, daysLeft } from '../../lib/quota'
import { command, isDesktop } from '../../lib/tauriBridge'
import { panelReadings } from '../../lib/antigravityPanel'
import { useLookItStore } from '../../store/useLookItStore'
import type { QuotaWindow, SubscriptionQuota } from '../../types/lookit'
import { QuotaBar } from '../common/QuotaBar'
import { ProviderIcon } from '../common/ProviderIcon'

function localTime(iso: string) {
  const d = new Date(iso)
  return new Date(d.getTime() - d.getTimezoneOffset() * 60_000).toISOString().slice(0, 19)
}

type EditorProps = {
  quota?: SubscriptionQuota
  window?: QuotaWindow
  close: () => void
}

function SubscriptionForm({ quota, window: w, close }: EditorProps) {
  const { upsertQuota, selectProvider, quotas } = useLookItStore()
  const [withWindow, setWithWindow] = useState(!!w)
  const [limit, setLimit] = useState(quota?.resetCardLimit ?? 0)
  const submit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const form = new FormData(event.currentTarget)
    const field = (name: string) => String(form.get(name) ?? '').trim()
    const name = quota?.name ?? field('name')
    const knownId = builtins.find(
      ([id, label]) =>
        (label === name || id === name.toLowerCase()) && !quotas.some((q) => q.providerId === id),
    )?.[0]
    const providerId = quota?.providerId ?? knownId ?? `custom-${crypto.randomUUID()}`
    let windows = quota?.windows ?? []
    if (withWindow) {
      const reset = field('reset') ? new Date(field('reset')) : null
      const hours = field('hours') ? Number(field('hours')) : null
      const window: QuotaWindow = {
        id: w?.id ?? 'main',
        label:
          w && hours === w.periodHours ? w.label : hours == null ? '手动额度' : hours + 'h 窗口',
        cadence: w && hours === w.periodHours ? w.cadence : 'rolling',
        remaining: Number(field('remaining')),
        periodHours: hours,
        billingDay:
          reset && (!w?.resetsAt || localTime(w.resetsAt) !== field('reset'))
            ? reset.getUTCDate()
            : (w?.billingDay ?? 1),
        resetsAt: reset?.toISOString() ?? null,
      }
      windows = w ? windows.map((item) => (item.id === w.id ? window : item)) : [...windows, window]
    }
    const renewal = field('auto')
    const ok = await upsertQuota({
      ...quota,
      providerId,
      name,
      plan: field('plan'),
      expiresOn: field('expiry') || null,
      autoRenew: renewal === '' ? null : renewal === 'yes',
      windows,
      resetCards: Number(field('cards')),
      resetCardLimit: limit,
      source: 'manual',
      statusNote: null,
      burnRate: null,
      resetLog: quota?.resetLog ?? [],
      lastSyncedAt: new Date().toISOString(),
    })
    if (ok) {
      close()
      if (!quota) selectProvider(providerId)
    }
  }
  return (
    <form className={quota ? 'edit-form' : 'tonal-card edit-form'} data-keyboard onSubmit={submit}>
      {!quota && (
        <>
          <h3 className="wide">添加订阅工具</h3>
          <label>
            工具名称
            <input
              name="name"
              list="lookit-tool-names"
              maxLength={64}
              required
              pattern={'.*\\S.*'}
            />
            <datalist id="lookit-tool-names">
              {builtins
                .filter(([id]) => !quotas.some((q) => q.providerId === id))
                .map(([id, label]) => (
                  <option value={label} key={id} />
                ))}
            </datalist>
          </label>
        </>
      )}
      <label>
        订阅方案
        <input
          name="plan"
          maxLength={64}
          required
          pattern={'.*\\S.*'}
          defaultValue={quota?.plan}
          placeholder="例如 Pro"
        />
      </label>
      <label>
        订阅到期日（可选）
        <input name="expiry" type="date" defaultValue={quota?.expiresOn ?? ''} />
      </label>
      <label>
        自动续费
        <select
          name="auto"
          defaultValue={quota?.autoRenew == null ? '' : quota.autoRenew ? 'yes' : 'no'}
        >
          <option value="">未设置</option>
          <option value="yes">开启</option>
          <option value="no">关闭</option>
        </select>
      </label>
      <label>
        可用重置卡
        <input
          name="cards"
          type="number"
          min="0"
          max={limit}
          required
          defaultValue={quota?.resetCards ?? 0}
        />
      </label>
      <label>
        重置卡总数
        <input
          type="number"
          min="0"
          max="9999"
          required
          value={limit}
          onChange={(e) => setLimit(Number(e.target.value))}
        />
      </label>
      {!w && (
        <label className="inline-label wide">
          <input
            type="checkbox"
            checked={withWindow}
            onChange={(e) => setWithWindow(e.target.checked)}
          />
          添加手动额度窗口
        </label>
      )}
      {withWindow && (
        <>
          <label>
            剩余额度（%）
            <input
              name="remaining"
              type="number"
              min="0"
              max="100"
              required
              defaultValue={w?.remaining}
            />
          </label>
          <label>
            刷新周期（小时）
            <input
              name="hours"
              type="number"
              min="1"
              max="8784"
              required={!w || w.periodHours != null}
              defaultValue={w?.periodHours ?? ''}
            />
          </label>
          <label className="wide">
            下次刷新（本地时间，可选）
            <input
              name="reset"
              type="datetime-local"
              step="1"
              defaultValue={w?.resetsAt ? localTime(w.resetsAt) : ''}
            />
          </label>
        </>
      )}
      <div className="actions wide">
        <button type="button" onClick={close}>
          取消
        </button>
        <button className="primary-btn">{quota ? '保存校准' : '添加'}</button>
      </div>
    </form>
  )
}

const builtins = [
  ['claude', 'Claude'],
  ['cursor', 'Cursor'],
  ['codex', 'Codex'],
  ['antigravity', 'Antigravity'],
  ['workbuddy', 'WorkBuddy'],
] as const

type Connection = 'available' | 'connected' | 'custom' | 'disabled'
type CliStatus = { installed: boolean; windows: boolean; connection: Connection }
const readCliStatus = () => command<CliStatus>('antigravity_cli_status', {},
  () => ({ installed: false, windows: false, connection: 'available' }))

function AntigravityQuotaInput({ hasQuota = true }: { hasQuota?: boolean }) {
  const importQuota = useLookItStore((s) => s.importAntigravityQuota)
  const fileInput = useRef<HTMLInputElement>(null)
  const [cli, setCli] = useState<CliStatus | null>(null)
  const connection = cli?.connection
  const [connecting, setConnecting] = useState(false)
  const [setupError, setSetupError] = useState('')
  const [feedback, setFeedback] = useState('')
  const [panel, setPanel] = useState<string | null>(null)
  const readings = panelReadings(panel ?? '')
  useEffect(() => {
    let active = true
    void readCliStatus()
      .then((result) => { if (active) setCli(result) })
      .catch((error) => { if (active) setSetupError(String(error)) })
    return () => { active = false }
  }, [])
  const changeCli = async (action: 'connect' | 'open' | 'disconnect') => {
    setConnecting(true)
    setSetupError('')
    setFeedback('')
    try {
      if (action === 'disconnect') {
        await command('disconnect_antigravity_cli', {}, () => undefined)
      } else {
        const result = action === 'connect'
          ? await command<Connection>('setup_antigravity_cli', {}, () => 'available')
          : connection
        if (cli?.windows && (action === 'open' || result === 'connected')) {
          await command('open_antigravity_cli', {}, () => undefined)
          setFeedback('已打开官方 CLI，请在该窗口完成首次设置或登录。')
        }
      }
    } catch (error) {
      setSetupError(String(error))
    } finally {
      try { setCli(await readCliStatus()) } catch (error) { setSetupError(String(error)) }
      setConnecting(false)
    }
  }
  return (
    <details className="log">
      <summary>接入 Antigravity 额度 <ChevronDown size={12} /></summary>
      <p role="status">{connection === 'custom' ? 'CLI 正在使用自定义状态栏。可以在下方导入额度快照。'
        : connection === 'disabled' ? '额度状态栏已停用。可在官方 CLI 中输入 /statusline enable 恢复。'
        : !cli ? (setupError ? '无法读取 CLI 设置。' : '正在检测官方 CLI…')
        : cli.windows && !cli.installed ? '启用后将从 Google 下载官方 CLI、配置额度同步并打开登录窗口。'
        : connection === 'connected' ? '状态栏已接入。已登录的 CLI 会话会在状态栏更新时同步额度。'
        : cli.installed ? '已检测到官方 CLI，可以直接接入额度同步。'
        : '安装并运行官方 CLI 后即可接入额度同步。'}</p>
      {cli && connection !== 'custom' && connection !== 'disabled' &&
        (connection !== 'connected' || !cli.installed) && (cli.windows || cli.installed) &&
        <button className="text-btn" disabled={!isDesktop || connecting} onClick={() => void changeCli('connect')}>
          {connecting ? '正在接入…' : cli.installed ? '启用额度同步' : '安装官方 CLI 并接入'}
        </button>}
      {cli?.windows && cli.installed && (connection === 'connected' || connection === 'disabled') &&
        <button className="text-btn" disabled={connecting} onClick={() => void changeCli('open')}>打开官方 CLI</button>}
      {(connection === 'connected' || connection === 'disabled') &&
        <button className="text-btn" disabled={connecting} onClick={() => void changeCli('disconnect')}>断开额度同步</button>}
      {setupError && <small role="alert">{setupError}</small>}
      {setupError && !cli && <button className="text-btn" onClick={async () => {
        try { setCli(await readCliStatus()); setSetupError('') } catch (error) { setSetupError(String(error)) }
      }}>重新检测</button>}
      {feedback && <small role="status">{feedback}</small>}
      {hasQuota && <>
        <button className="text-btn" disabled={!isDesktop} onClick={() => setPanel(panel === null ? '' : null)}>
          {panel === null ? '粘贴桌面额度' : '收起粘贴框'}
        </button>
        {panel !== null && <div className="panel-quota-input" data-keyboard>
          <label>从 Antigravity 设置页复制模型名称及剩余百分比
            <textarea rows={3} maxLength={8192} value={panel} placeholder="Gemini Models · 周额度剩余 78%"
              onChange={(event) => { setPanel(event.target.value); setFeedback('') }} />
          </label>
          {readings.map((r) => <div className="detail-row" key={r.label}><span>{r.label}</span><strong>{r.remaining}%</strong></div>)}
          {panel.trim() && !readings.length && <small>未识别到模型及剩余百分比</small>}
          {readings.length > 0 && <button className="text-btn" onClick={async () => {
            if (await importQuota(readings)) { setPanel(null); setFeedback('桌面额度快照已保存') }
          }}>用这 {readings.length} 项更新额度快照</button>}
        </div>}
        <input type="file" ref={fileInput} accept=".json,application/json" hidden onChange={async (event) => {
          const file = event.currentTarget.files?.[0]
          event.currentTarget.value = ''
          if (file) setFeedback(await importQuota(file) ? '额度快照已导入' : '')
        }} />
        <button className="text-btn" disabled={!isDesktop} onClick={() => fileInput.current?.click()}>导入额度 JSON</button>
      </>}
    </details>
  )
}

function QuotaCard({ quota: q, now }: { quota: SubscriptionQuota; now: number }) {
  const { selectedProviderId, selectProvider, useResetCard, deleteQuota, privacyMode } =
    useLookItStore()
  const open = q.providerId === selectedProviderId
  const [target, setTarget] = useState(q.windows[0]?.id)
  const [action, setAction] = useState<'reset' | 'edit' | 'delete' | null>(null)
  const selected = q.windows.find((w) => w.id === target) ?? q.windows[0]
  const left = daysLeft(q.expiresOn, now)
  const tone = left === null ? '' : left < 0 ? 'error' : left <= 7 ? 'warning' : ''
  const hasCards = q.resetCardLimit > 0 || q.resetCards > 0
  const toggle = () => {
    setAction(null)
    selectProvider(open ? null : q.providerId)
  }
  const beginReset = () => {
    selectProvider(q.providerId)
    setAction('reset')
  }
  const sample = q.providerId === 'antigravity' && q.source === 'live'
  const source = { detected: '本地', manual: '手动', live: sample ? '快照' : '实时' }[q.source]
  return (
    <article
      id={'quota-' + q.providerId}
      className={'tonal-card quota-card' + (open ? ' selected' : '')}
    >
      <button className="quota-heading" onClick={toggle} aria-expanded={open}>
        <ProviderIcon id={q.providerId} size={28} />
        <strong className="ellipsis">{q.name}</strong>
        <span className="plan-tag ellipsis">{privacyMode ? '•••' : q.plan}</span>
        <small
          className="sync-label push"
          title={
            q.lastSyncedAt ? '最近更新 ' + new Date(q.lastSyncedAt).toLocaleString() : undefined
          }
        >
          <i className={'status-dot ' + (q.source === 'live' ? 'tone-tertiary' : '')} />
          {source}
        </small>
        {open ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
      </button>
      <div className="quota-tracks">
        {(!q.windows.length || q.statusNote) && (
          <p className="quota-note">
            {privacyMode
              ? q.windows.length
                ? '状态说明已隐藏'
                : '未同步额度'
              : (q.statusNote ?? '本地未提供实时额度，可展开手动校准或接入遥测')}
          </p>
        )}
        {q.windows.map((w) => (
          <div className="quota-track" key={w.id}>
            <div className="line">
              <span>{w.label}</span>
              <small className="num push" title="距离下次刷新">
                {countdown(w.resetsAt, now, true)}
              </small>
              <strong className="num pct">{w.remaining}%</strong>
            </div>
            <QuotaBar value={w.remaining} label={w.label + '剩余'} />
          </div>
        ))}
      </div>
      <div className="quota-meta">
        <div title={q.expiresOn ?? undefined} className={'expiry tone-' + (tone || 'muted')}>
          <CalendarDays size={13} />
          {q.expiresOn && left !== null ? (
            <span>
              {q.expiresOn.slice(5).replace('-', '/')} 到期 ·{' '}
              {left < 0 ? '已过期' : left === 0 ? '今天' : '剩 ' + left + ' 天'}
            </span>
          ) : (
            <span>未设置到期日</span>
          )}
          {q.expiresOn && q.autoRenew === true && (
            <span className="renewal" title="自动续费">
              <RefreshCw size={10} />
              续费
            </span>
          )}
        </div>
        {hasCards && (
          <div className="card-ledger">
            <Ticket size={13} />
            <span>
              重置卡 {q.resetCards}/{q.resetCardLimit} 张
            </span>
            <button onClick={beginReset} disabled={q.resetCards === 0 || !selected}>
              使用 1 张
            </button>
          </div>
        )}
      </div>
      {open && (
        <div className="quota-detail">
          {sample && q.lastSyncedAt && <small>最近记录 · {new Date(q.lastSyncedAt).toLocaleString()}</small>}
          {q.providerId === 'antigravity' && <AntigravityQuotaInput />}
          {selected && (
            <div className="detail-row">
              <small>消耗速率</small>
              <span>
                {q.burnRate == null
                  ? '暂无估算'
                  : '约 ' + Number(q.burnRate.toFixed(2)) + '% / 小时'}
              </span>
            </div>
          )}
          {selected && (
            <div className="window-choice">
              <small>操作窗口</small>
              <div className="filters">
                {q.windows.map((w) => (
                  <button
                    key={w.id}
                    aria-pressed={w.id === selected.id}
                    onClick={() => setTarget(w.id)}
                  >
                    {w.label}
                  </button>
                ))}
              </div>
            </div>
          )}
          {action === 'reset' && selected && hasCards && (
            <div className="confirm-line">
              <span>使用 1 张卡将「{selected.label}」恢复至 100%？</span>
              <div className="actions">
                <button onClick={() => setAction(null)}>取消</button>
                <button
                  className="primary-btn"
                  onClick={() => {
                    setAction(null)
                    void useResetCard(q.providerId, selected.id)
                  }}
                >
                  确认使用
                </button>
              </div>
            </div>
          )}
          {(hasCards || q.resetLog.length > 0) && (
            <details className="log">
              <summary>
                <History size={13} />
                重置记录 <span className="num">{q.resetLog.length}</span>
                <ChevronDown size={12} />
              </summary>
              {q.resetLog.map((log) => (
                <div className="detail-row" key={log.id}>
                  <small>
                    {new Date(log.usedAt).toLocaleString('zh-CN', {
                      month: '2-digit',
                      day: '2-digit',
                      hour: '2-digit',
                      minute: '2-digit',
                    })}
                  </small>
                  <span>
                    {q.windows.find((w) => w.id === log.windowId)?.label ?? log.windowId} ·{' '}
                    {log.previousRemaining}% → 100%
                  </span>
                </div>
              ))}
              {!q.resetLog.length && <small>尚未使用重置卡</small>}
            </details>
          )}
          {action === 'edit' ? (
            <SubscriptionForm
              key={selected?.id}
              quota={q}
              window={selected}
              close={() => setAction(null)}
            />
          ) : (
            <div className="line">
              <button className="text-btn" onClick={() => setAction('edit')}>
                <Pencil />
                手动校准
              </button>
              <button className="text-btn push" onClick={() => setAction('delete')}>
                <Trash2 />
                移除工具
              </button>
            </div>
          )}
          {action === 'delete' && (
            <div className="confirm-line">
              <span>移除 {q.name} 和对应重置记录？</span>
              <div className="actions">
                <button onClick={() => setAction(null)}>取消</button>
                <button className="danger-btn" onClick={() => void deleteQuota(q.providerId)}>
                  确认移除
                </button>
              </div>
            </div>
          )}
        </div>
      )}
    </article>
  )
}

export function QuotasTab() {
  const quotas = useLookItStore((s) => s.quotas)
  const scanLocalNow = useLookItStore((s) => s.scanLocalNow)
  const now = useCountdownTick()
  const [adding, setAdding] = useState(false)
  const [scanning, setScanning] = useState(false)
  return (
    <div className="tab-content">
      <div className="section-head">
        <h2>订阅工具</h2>
        <small className="push">{quotas.length} 个工具</small>
        <button
          className="icon-btn scan-btn"
          disabled={!isDesktop || scanning}
          aria-label="立即扫描订阅工具"
          title={isDesktop ? '立即扫描订阅工具' : '本地扫描需要桌面版'}
          onClick={async () => {
            setScanning(true)
            try {
              await scanLocalNow()
            } finally {
              setScanning(false)
            }
          }}
        >
          <ScanLine />
        </button>
      </div>
      <div className="card-list">
        {!quotas.length && !adding && (
          <p className="tonal-card quota-note" role="status">
            {scanning ? '正在扫描本地工具…' : '尚无订阅工具。可立即扫描本机，或手动添加。'}
          </p>
        )}
        {quotas.map((q) => (
          <QuotaCard key={q.providerId} quota={q} now={now} />
        ))}
      </div>
      {isDesktop && !quotas.some((q) => q.providerId === 'antigravity') &&
        <AntigravityQuotaInput hasQuota={false} />}
      {adding ? (
        <SubscriptionForm close={() => setAdding(false)} />
      ) : (
        <button className="add-tool" onClick={() => setAdding(true)}>
          <Plus size={14} />
          添加订阅工具
        </button>
      )}
    </div>
  )
}
