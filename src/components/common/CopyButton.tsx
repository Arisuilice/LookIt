import { useEffect, useRef, useState } from 'react'
import { Check, Copy, CircleAlert } from 'lucide-react'

export function CopyButton({ text, label }: { text: string; label: string }) {
  const [status, setStatus] = useState<'idle' | 'copied' | 'failed'>('idle')
  const timer = useRef<number>(0)
  useEffect(() => () => clearTimeout(timer.current), [])
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text)
      setStatus('copied')
    } catch {
      setStatus('failed')
    }
    clearTimeout(timer.current)
    timer.current = window.setTimeout(() => setStatus('idle'), 1800)
  }
  const name = status === 'idle' ? label : status === 'copied' ? '已复制' : '复制失败'
  return (
    <>
      <button type="button" className="icon-btn" onClick={copy} aria-label={label} title={name}>
        {status === 'idle' ? <Copy /> : status === 'copied' ? <Check /> : <CircleAlert />}
      </button>
      <span className="sr-only" role="status">
        {status !== 'idle' && name}
      </span>
    </>
  )
}
