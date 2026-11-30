export interface PanelReading {
  label: string
  remaining: number
}

// Accept only model rows from the user's selection. A percentage can follow
// its label on the next line when copying a rendered quota track.
export function panelReadings(text: string): PanelReading[] {
  const rows = new Map<string, number>()
  let model = ''
  let period = ''
  for (const raw of text.slice(0, 8192).split(/\r?\n/)) {
    const line = raw.trim()
    if (!line) continue
    if (/已用|已使用|消耗|上下文|\b(?:used|consumed|context)\b/i.test(line)) {
      model = ''
      period = ''
      continue
    }
    const value = line.match(/(?:^|[^\d.\-])(\d{1,3}(?:\.\d+)?)\s*[%％]/)
    const label = line.split(/\d+(?:\.\d+)?\s*[%％]|\b(?:weekly|daily|five.hour|5\s*h(?:our)?)\b|每周|周额度|每日|日额度|5\s*小时|剩余|remaining/i)[0].trim()
    if (/^(?:gemini|claude|gpt|third.party|第三方)/i.test(label)) {
      model = label.replace(/[\s·:：|–—-]+$/, '').slice(0, 64)
      period = ''
    } else if (!value && !/quota|limit|remaining|weekly|daily|five.hour|5\s*h|剩余|额度|每周|每天|小时/i.test(line)) {
      model = ''
      period = ''
    }
    if (/weekly|每周|周额度/i.test(line)) period = '周额度'
    if (/five.hour|5\s*(?:hours?|h\b|小时)/i.test(line)) period = '5h'
    if (/daily|每日|日额度/i.test(line)) period = '日额度'
    if (model && value && Number(value[1]) <= 100 && !/重置|refresh|reset/i.test(line.slice(0, value.index))) {
      rows.set(period ? model + ' · ' + period : model, Math.round(Number(value[1])))
      period = ''
    }
  }
  return Array.from(rows, ([label, remaining]) => ({ label, remaining })).slice(0, 64)
}
