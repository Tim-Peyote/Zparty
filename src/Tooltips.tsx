import { useEffect } from 'react'

// One transient hint for icon controls, including portalled dialogs and fullscreen.
export function Tooltips() {
  useEffect(() => {
    let target: HTMLElement | undefined, timer: number | undefined
    const tip = document.createElement('div')
    tip.id = 'control-tip'
    tip.setAttribute('role', 'tooltip')
    if (typeof tip.showPopover === 'function') tip.popover = 'manual'
    function clear() {
      clearTimeout(timer)
      if (target?.getAttribute('aria-describedby') === tip.id) target.removeAttribute('aria-describedby')
      target = undefined
      tip.remove()
    }
    function find(node: EventTarget | null) {
      return node instanceof Element
        ? node.closest<HTMLElement>('[data-tip],button.icon[aria-label]')
        : null
    }
    function schedule(node: HTMLElement | null, delay: number) {
      if (node === target) return
      clear()
      if (!node || node.matches(':disabled,[role=combobox][aria-expanded=true]')) return
      target = node
      timer = window.setTimeout(() => {
        if (!node.isConnected || node !== target) return clear()
        const text = node.dataset.tip || node.getAttribute('aria-label')
        if (!text) return clear()
        tip.textContent = text
        tip.className = 'uiHint' + (document.querySelector('.workspace.chalk') ? ' light' : '')
        const container = node.closest('dialog') || document.fullscreenElement || document.body
        container.append(tip)
        tip.showPopover?.()
        const r = node.getBoundingClientRect()
        const x = Math.min(
          innerWidth - tip.offsetWidth - 8,
          Math.max(8, (r.left + r.right - tip.offsetWidth) / 2),
        )
        const y = r.top > tip.offsetHeight + 14 ? r.top - tip.offsetHeight - 8 : r.bottom + 8
        tip.style.left = x + 'px'
        tip.style.top = Math.max(6, Math.min(innerHeight - tip.offsetHeight - 6, y)) + 'px'
        if (!node.hasAttribute('aria-describedby') && text !== node.getAttribute('aria-label'))
          node.setAttribute('aria-describedby', tip.id)
      }, delay)
    }
    function hover(e: PointerEvent) {
      if (e.pointerType !== 'touch') schedule(find(e.target), 300)
    }
    function out(e: PointerEvent) {
      if (target && !(e.relatedTarget instanceof Node && target.contains(e.relatedTarget))) clear()
    }
    function focus(e: FocusEvent) {
      const el = find(e.target)
      if (el?.matches(':focus-visible')) schedule(el, 80)
    }
    function key(e: KeyboardEvent) {
      if (e.key === 'Escape') clear()
    }
    document.addEventListener('pointerover', hover)
    document.addEventListener('pointerout', out)
    document.addEventListener('focusin', focus)
    document.addEventListener('focusout', clear)
    document.addEventListener('keydown', key, true)
    document.addEventListener('pointerdown', clear, true)
    document.addEventListener('scroll', clear, true)
    window.addEventListener('resize', clear)
    window.addEventListener('blur', clear)
    return () => {
      clear()
      document.removeEventListener('pointerover', hover)
      document.removeEventListener('pointerout', out)
      document.removeEventListener('focusin', focus)
      document.removeEventListener('focusout', clear)
      document.removeEventListener('keydown', key, true)
      document.removeEventListener('pointerdown', clear, true)
      document.removeEventListener('scroll', clear, true)
      window.removeEventListener('resize', clear)
      window.removeEventListener('blur', clear)
    }
  }, [])
  return null
}
