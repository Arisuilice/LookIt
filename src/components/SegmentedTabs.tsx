import { motion } from 'motion/react'
import { useLookItStore } from '../store/useLookItStore'
import type { ActiveTab } from '../types/lookit'

const tabs: [ActiveTab, string][] = [
  ['overview', '总览'],
  ['tasks', '任务'],
  ['quotas', '额度'],
]
export function SegmentedTabs() {
  const { activeTab, setTab, showSettings } = useLookItStore()
  return (
    <nav className="segments" aria-label="面板导航">
      {tabs.map(([tab, label]) => {
        const selected = !showSettings && tab === activeTab
        return (
          <button
            key={tab}
            aria-current={selected ? 'page' : undefined}
            onClick={() => setTab(tab)}
          >
            {selected && (
              <motion.span
                className="segment-active"
                layoutId="active-tab"
                transition={{ duration: 0.25, ease: [0.05, 0.7, 0.1, 1] }}
              />
            )}
            <span>{label}</span>
          </button>
        )
      })}
    </nav>
  )
}
