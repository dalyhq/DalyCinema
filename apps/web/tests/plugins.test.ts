import type { PluginSetting } from '../app/api/types'
import { describe, expect, test } from 'bun:test'
import { mdBlocks, mdSpans } from '../app/utils/markdown'
import { pluginChanges, pluginForm, pluginGroups, pluginIssues, pluginMood, pluginShown, pluginValues } from '../app/utils/plugin'
import { deedIcon, mainAbility, ownImage, signOf } from '../app/utils/sign'

const settings: PluginSetting[] = [
  { key: 'on', label: 'Оценки', kind: 'switch', default: true, group: 'Что брать' },
  { key: 'votes', label: 'Голоса', kind: 'number', min: 1, max: 100, required: true, when: { key: 'on', is: true }, group: 'Что брать' },
  { key: 'langs', label: 'Языки', kind: 'choice', many: true, options: [{ value: 'ru', label: 'Русский' }, { value: 'uk', label: 'Українська' }], default: ['ru'] },
  { key: 'skip', label: 'Пропускать', kind: 'list' },
]
describe('настройки плагина: списки, условия, пределы', () => {
  test('список в поле — строками, несколько значений — массивом', () => {
    expect(pluginForm(settings, { skip: ['а', 'б'] })).toEqual({ on: true, votes: '', langs: ['ru'], skip: 'а\nб' })
  })
  test('отправляем только изменённое', () => {
    const saved = { skip: ['а', 'б'], votes: 5 }
    const f = pluginForm(settings, saved)
    expect(pluginChanges(settings, saved, f)).toEqual({})
    expect(pluginChanges(settings, saved, { ...f, skip: ' а \n\nб\n' })).toEqual({})
    expect(pluginChanges(settings, saved, { ...f, skip: 'а\nв', langs: ['ru', 'uk'] })).toEqual({ skip: ['а', 'в'], langs: ['ru', 'uk'] })
    expect(pluginChanges(settings, saved, { ...f, skip: '', langs: [] })).toEqual({ skip: '', langs: [] })
  })
  test('неуместную настройку не показываем, не требуем и не отправляем', () => {
    const f = { ...pluginForm(settings, {}), on: false }
    expect(pluginShown(settings, f).map(s => s.key)).toEqual(['on', 'langs', 'skip'])
    expect(pluginIssues(settings, f, [])).toEqual({})
    expect(pluginChanges(settings, {}, { ...f, votes: '7' })).toEqual({ on: false })
    expect(Object.keys(pluginValues(settings, f))).toEqual(['on', 'langs', 'skip'])
  })
  test('условие сравнивает и со значением по умолчанию', () => {
    const list: PluginSetting[] = [{ key: 'n', label: '', kind: 'number', default: 2 }, { key: 'x', label: '', kind: 'text', when: { key: 'n', is: 2 } }]
    expect([pluginShown(list, { n: '', x: '' }).length, pluginShown(list, { n: '2,0', x: '' }).length, pluginShown(list, { n: '3', x: '' }).length]).toEqual([2, 2, 1])
  })
  test('пределы числа', () => {
    const f = pluginForm(settings, {})
    expect([pluginIssues(settings, f, []), pluginIssues(settings, { ...f, votes: '0' }, []), pluginIssues(settings, { ...f, votes: '100' }, [])]).toEqual([{ votes: 'required' }, { votes: 'range' }, {}])
  })
  test('группы собираются вместе', () => {
    expect(pluginGroups(settings).map(g => [g.name, g.items.length])).toEqual([['Что брать', 2], [null, 2]])
  })
  test('картинка — только своя или data:', () => {
expect(['https://evil.example.org/x.svg', '//evil.example.org/x', '/\\evil.example.org/x', 'data:text/html,x', 'data:image/svg+xml,<svg/>', '/api/plugins/1/icon'].map(ownImage)).toEqual([null, null, null, null, 'data:image/svg+xml,<svg/>', '/api/plugins/1/icon'])
  })
})

describe('простой Markdown', () => {
  test('заголовки, списки, абзацы и код', () => {
    expect(mdBlocks('# А\nраз\nдва\n\n- а\n- б\n\n1. в\n```\n<b>\n```').map(b => b.kind)).toEqual(['title', 'text', 'list', 'list', 'code'])
  })
  test('опасная ссылка остаётся словом', () => {
    expect(mdSpans('[жми](javascript:alert(1))')[0]).toEqual({ kind: 'text', text: 'жми' })
    expect(mdSpans('**а** [б](https://example.org)').at(-1)).toEqual({ kind: 'link', text: 'б', href: 'https://example.org' })
  })
})

describe('знаки и состояние', () => {
  const p = { settings: [], values: {}, hasSecrets: [], enabled: true }
  test('у плагина с несколькими делами знак главного', () => {
    expect([mainAbility(['schedule', 'events', 'subtitles']), mainAbility(['schedule']), mainAbility([]), mainAbility(null)]).toEqual(['subtitles', 'schedule', null, null])
    expect([signOf('чужое'), signOf(null)]).toEqual(['ph:puzzle-piece', 'ph:puzzle-piece'])
    expect([deedIcon('star'), deedIcon('ph:skull')]).toEqual(['ph:star', signOf('actions')])
  })
  test('сначала говорим о том, что мешает работать', () => {
    const now = Date.parse('2026-01-01T12:00:00Z')
    expect(pluginMood({ ...p, lastError: 'нет ответа', restingUntil: '2026-01-01T12:30:00Z' }, now)).toBe('rests')
    expect(pluginMood({ ...p, lastError: 'нет ответа', restingUntil: '2026-01-01T11:30:00Z', update: '2' }, now)).toBe('failed')
    expect(pluginMood({ ...p, settings: [{ key: 'k', label: 'Ключ', kind: 'secret', required: true }], update: '2' }, now)).toBe('lacks')
    expect(pluginMood({ ...p, update: '2' }, now)).toBe('update')
    expect([pluginMood(p, now), pluginMood({ ...p, enabled: false, lastError: 'старое' }, now)]).toEqual(['works', 'off'])
  })
})
