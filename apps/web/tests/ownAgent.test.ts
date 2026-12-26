import { expect, test } from 'bun:test'
import { agentCommands, agentReaches, systemHere } from '../app/utils/ownAgent'
import { mayOwnAgent } from '../app/utils/people'

const site = 'https://cinema.example'
test('команды подключения: готовая программа и сборка из исходников', () => {
  const win = agentCommands('windows', { os: 'windows', arch: 'x86_64', file: 'dalycinema-agent-windows-x86_64.exe', sizeBytes: 1 }, site, 'ABCD2345')
  expect(win.get).toBeNull()
  expect(win.pair).toBe('.\\dalycinema-agent-windows-x86_64.exe setup https://cinema.example ABCD-2345')
  const linux = agentCommands('linux', { os: 'linux', arch: 'aarch64', file: 'dalycinema-agent-linux-aarch64', sizeBytes: 1 }, site, 'ABCD2345')
  expect(linux.get).toContain('https://cinema.example/api/agent/files/dalycinema-agent-linux-aarch64')
  expect(agentCommands('linux', null, site, 'ABCD2345').run).toBe('dalycinema-agent run')
})
test('токен уходит только по https, сам себе компьютер — исключение', () => {
  expect([site, 'http://localhost:8500', 'http://192.168.1.5:8500'].map(agentReaches)).toEqual([true, true, false])
})
test('система угадывается по браузеру, телефон — не Linux', () => {
  expect(['Mozilla (Windows NT 10.0)', 'Mozilla (X11; Linux x86_64)', 'Mozilla (Linux; Android 16)'].map(systemHere)).toEqual(['windows', 'linux', 'mac'])
})
test('свой агент по умолчанию — у тех, кто сам выбирает раздачи', () => {
  expect(mayOwnAgent({ roles: ['viewer', 'finder'], limits: {} } as never)).toBe(true)
  expect(mayOwnAgent({ roles: ['viewer'], limits: {} } as never)).toBe(false)
  expect(mayOwnAgent({ roles: ['viewer'], limits: { ownAgent: true } } as never)).toBe(true)
})
