import { Boxes } from 'lucide-react'

export function ProviderIcon({ id, size = 26 }: { id: string; size?: number }) {
  let mark
  switch (id) {
    case 'claude':
      mark = (
        <g stroke="currentColor" fill="none">
          {Array.from({ length: 12 }, (_, i) => (
            <path
              key={i}
              d={i % 2 ? 'M12 11.5L11 3' : 'M12 11.5L12.7 2'}
              strokeWidth={i % 3 ? 1.7 : 2.2}
              transform={'rotate(' + i * 30 + ' 12 12)'}
            />
          ))}
        </g>
      )
      break
    case 'cursor':
      mark = (
        <>
          <path d="m12 2 9 5-9 5-9-5Z" fill="currentColor" />
          <path d="m3 8.5 8.4 4.7v9L3 17.1Z" fill="currentColor" opacity=".6" />
          <path d="m21 8.5-8.4 4.7v9l4.2-6.1 4.2-2.3Z" fill="currentColor" />
        </>
      )
      break
    case 'codex':
      mark = (
        <g fill="none" stroke="currentColor" strokeWidth="1.45" strokeLinejoin="round">
          {Array.from({ length: 6 }, (_, i) => (
            <path
              key={i}
              d="M12 4.2C15 1.7 19.4 4.2 19.4 7.5v5.2l-7.3 4.2-3.8-2.2V9.9l4-2.3"
              transform={'rotate(' + i * 60 + ' 12 12)'}
            />
          ))}
        </g>
      )
      break
    case 'workbuddy':
      mark = <path d="m2 6 4.4 12L12 8l5.6 10L22 6" fill="none" stroke="currentColor" strokeWidth="2.8" strokeLinecap="round" strokeLinejoin="round" />
      break
    case 'antigravity':
      mark = (
        <>
          <path
            d="M3 17.8c3.4 0 4.9-2.5 6.5-7.7L11.7 4c.1-.4.6-.4.8 0l2.2 6.1c1.6 5.2 3.1 7.7 6.3 7.7"
            fill="none"
            stroke="currentColor"
            strokeWidth="2.8"
            strokeLinecap="round"
          />
          <circle cx="12" cy="17" r="1.45" fill="currentColor" />
        </>
      )
      break
    default:
      mark = null
  }
  return (
    <span
      className={'provider-icon provider-' + (mark ? id : 'custom')}
      style={{ width: size, height: size }}
      aria-hidden="true"
    >
      {mark ? (
        <svg viewBox="0 0 24 24" width={size * 0.68} height={size * 0.68}>
          {mark}
        </svg>
      ) : (
        <Boxes size={size * 0.65} />
      )}
    </span>
  )
}
