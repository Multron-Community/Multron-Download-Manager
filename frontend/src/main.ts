import { mount, type Component } from 'svelte'
import './style.css'

window.addEventListener('contextmenu', (e) => {
  if (e.defaultPrevented) return
  const target = e.target as HTMLElement | null
  if (target?.closest('input, textarea, [contenteditable="true"]')) return
  if (window.getSelection()?.toString().trim()) return
  e.preventDefault()
})

const hash = location.hash
const load: Promise<{ default: Component }> =
  hash === '#notice'
    ? import('./components/windows/NoticeApp.svelte')
    : hash.startsWith('#ask=')
      ? import('./components/windows/AskApp.svelte')
      : hash.startsWith('#confirm=')
        ? import('./components/windows/ConfirmApp.svelte')
        : import('./App.svelte')

export default load.then(({ default: Root }) => mount(Root, { target: document.getElementById('app')! }))
