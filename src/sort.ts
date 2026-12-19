// Pointer capture leaves the native WebView file drop target available.
export function sortable(event: PointerEvent, scope: string, move: (from: string, to: string, after: boolean) => void) {
  if (event.button !== 0 || !event.isPrimary) return
  const row = event.currentTarget as HTMLElement
  const tree = row.closest('.tree') as HTMLElement
  const from = row.dataset.key!
  let target: HTMLElement | undefined, after = false, active = false, frame = 0
  let x = event.clientX, y = event.clientY
  const clear = () => target?.classList.remove('insert-top', 'insert-bottom')
  function update() {
    clear()
    const box = tree.getBoundingClientRect()
    target = undefined
    if (x < box.left || x > box.right || y < box.top || y > box.bottom) return
    const rows = [...tree.querySelectorAll<HTMLElement>('[data-sort]')].filter(el => el.dataset.sort === scope)
    let distance = Infinity
    for (const el of rows) {
      const r = el.getBoundingClientRect()
      const delta = y - r.top - r.height / 2
      if (Math.abs(delta) < distance) {
        distance = Math.abs(delta)
        target = el
        after = delta > 0
      }
    }
    if (target && target !== row) target.classList.add(after ? 'insert-bottom' : 'insert-top')
  }
  function scroll() {
    const box = tree.getBoundingClientRect()
    const by = y < box.top + 28 ? -7 : y > box.bottom - 28 ? 7 : 0
    if (by && x >= box.left && x <= box.right) {
      tree.scrollTop += by
      update()
    }
    frame = requestAnimationFrame(scroll)
  }
  function drag(e: PointerEvent) {
    if (e.pointerId !== event.pointerId) return
    x = e.clientX
    y = e.clientY
    if (!active) {
      if (Math.hypot(x - event.clientX, y - event.clientY) < 5) return
      active = true
      row.setPointerCapture(event.pointerId)
      row.classList.add('moving')
      tree.classList.add('sorting')
      scroll()
    }
    update()
  }
  function finish(e: Event) {
    window.removeEventListener('pointermove', drag)
    window.removeEventListener('pointerup', finish)
    window.removeEventListener('pointercancel', finish)
    window.removeEventListener('blur', finish)
    window.removeEventListener('keydown', cancel)
    if (!active) return
    cancelAnimationFrame(frame)
    clear()
    row.classList.remove('moving')
    tree.classList.remove('sorting')
    const suppress = (click: MouseEvent) => click.stopImmediatePropagation()
    window.addEventListener('click', suppress, true)
    setTimeout(() => window.removeEventListener('click', suppress, true), 0)
    if (e.type === 'pointerup' && target && target !== row) move(from, target.dataset.key!, after)
  }
  function cancel(e: KeyboardEvent) { if (e.key === 'Escape') finish(e) }
  window.addEventListener('pointermove', drag)
  window.addEventListener('pointerup', finish)
  window.addEventListener('pointercancel', finish)
  window.addEventListener('keydown', cancel)
  window.addEventListener('blur', finish)
}

export function reorder<T>(items: T[], key: (item: T) => string, from: string, to: string, after: boolean) {
  const index = items.findIndex(item => key(item) === from)
  if (index < 0 || from === to || !items.some(item => key(item) === to)) return
  const [item] = items.splice(index, 1)
  items.splice(items.findIndex(t => key(t) === to) + Number(after), 0, item)
}
