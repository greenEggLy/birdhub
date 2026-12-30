import test from 'node:test'
import assert from 'node:assert/strict'
import { albumsFor, countsFor, coverOf, makeTree, speciesList } from '../src/atlasLogic.ts'

const taxa = [
  { rank: 'order', seq: 1, parent: null, zh: '甲目' },
  { rank: 'family', seq: 2, parent: 1, zh: '甲科' },
  { rank: 'genus', seq: 3, parent: 2, zh: '乙类样鸟属' },
  { rank: 'species', seq: 4, parent: 3, id: 'y', zh: '乙类样鸟', china: true },
  { rank: 'genus', seq: 5, parent: 2, zh: '丙类样鸟属' },
  { rank: 'species', seq: 6, parent: 5, id: 'b', zh: '丙类样鸟', china: true },
  { rank: 'species', seq: 7, parent: 5, id: 'w', zh: '丙鸟', china: false },
  { rank: 'order', seq: 8, parent: null, zh: '乙目' },
  { rank: 'family', seq: 9, parent: 8, zh: '乙科' },
  { rank: 'genus', seq: 10, parent: 9, zh: '丙属' },
  { rank: 'species', seq: 11, parent: 10, id: 'p', zh: '样例鸟', china: true },
]
const tree = makeTree(taxa, false)
const group = {
  id: 2,
  files: ['A.ARW', 'A.jpg'],
  birds: [
    { id: 'b', featured: true },
    { id: 'y', featured: false },
  ],
}
const single = { id: 1, files: ['B.ORF'], birds: [{ id: 'b', featured: false }] }
const albums = albumsFor([single, group, { id: 3, birds: [] }])

test('photo versions do not count twice and branch progress counts species, not photos', () => {
  assert.equal(albums.get('y').length, 1)
  assert.equal(albums.get('b').length, 2)
  assert.equal(albums.get('b')[0].photo, group)
  const { counts, total } = countsFor(tree, albums)
  assert.equal(total, 2)
  assert.equal(counts.get(1), 2)
  assert.equal(counts.get(2), 2)
  assert.equal(counts.get(5), 1)
  assert.equal(counts.has(8), false)
  assert.equal(tree.nodes.get(1).total, 3)
  assert.deepEqual(
    tree.species.get('b').ancestors.map((n) => n.seq),
    [1, 2, 5],
  )
})

test('default collection hides uncollected species, full tree restores them, and sorting is independent', () => {
  const ids = (full, seq, name = false) =>
    speciesList(tree, albums, full, tree.nodes.get(seq), undefined, name).map((n) => n.id)
  assert.deepEqual(ids(false), ['y', 'b'])
  assert.deepEqual(ids(false, undefined, true), ['b', 'y'])
  assert.deepEqual(ids(true), ['y', 'b', 'w', 'p'])
  assert.deepEqual(ids(false, 5), ['b'])
  assert.deepEqual(ids(true, 5), ['b', 'w'])
  assert.deepEqual(ids(false, 8), [])
  assert.deepEqual(ids(true, 8), ['p'])
  assert.deepEqual(speciesList(tree, new Map(), false, undefined, undefined, false), [])
  const afterRemoval = albumsFor([single])
  assert.equal(countsFor(tree, afterRemoval).counts.has(3), false)
})

test('China scope changes denominators, and searches span branches without leaking other modes', () => {
  const china = makeTree(taxa, true)
  assert.equal(china.nodes.get(1).total, 2)
  assert.equal(china.species.size, 3)
  const matches = [{ id: 'w' }, { id: 'p' }, { id: 'b' }]
  const results = (t, full) => speciesList(t, albums, full, t.nodes.get(3), matches, false).map((n) => n.id)
  assert.deepEqual(results(tree, true), ['w', 'p', 'b'])
  assert.deepEqual(results(tree, false), ['b'])
  assert.deepEqual(results(china, true), ['p', 'b'])
})

test('pinned cover overrides available featured photo, automatic cover avoids an offline file', () => {
  const entries = albums.get('b')
  assert.equal(coverOf(entries, () => true).photo, group)
  assert.equal(coverOf(entries, (p) => p.id === 1).photo, single)
  const manual = entries.map((e) => ({ ...e, tag: { ...e.tag, cover: e.photo.id === 1 } }))
  assert.equal(coverOf(manual, () => true).photo, single)
  assert.equal(
    coverOf([], () => true),
    undefined,
  )
})
