import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { connectionCellText, connectionRank, connectionText, mergeConnections } from './connections.ts';
import { en } from './i18n/en.ts';
import { ko } from './i18n/ko.ts';

const SAMPLED_AT_MS = 1_700_000_000_000;
const MINUTE = 60;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

const translate = (messages) => (key, params = {}) => messages[key].replace(/\{(\w+)\}/g, (_, name) => String(params[name]));

/** A server met `watched` seconds before the sample and last seen connected `idle` seconds before it. */
const record = ({ count = 0, idle = count > 0 ? 0 : null, watched = 2 * DAY }) => ({
  connection_count: count,
  last_connected_at_ms: idle === null ? null : SAMPLED_AT_MS - idle * 1000,
  watched_since_ms: SAMPLED_AT_MS - watched * 1000,
});

const inKorean = (values) => connectionText(translate(ko), 'ko', record(values), SAMPLED_AT_MS);
const inEnglish = (values) => connectionText(translate(en), 'en', record(values), SAMPLED_AT_MS);
const cell = (values) => connectionCellText(translate(ko), 'ko', record(values), SAMPLED_AT_MS);

describe('connections', () => {
  describe('connectionText', () => {
    it('counts the open connections', () => {
      assert.equal(inKorean({ count: 2 }), '접속 2');
    });

    it('says when the last one was seen once they closed, however short the watch', () => {
      assert.equal(inKorean({ idle: 3 * MINUTE + 20 }), '마지막 접속 3분 전');
      assert.equal(inKorean({ idle: 40, watched: MINUTE }), '마지막 접속 40초 전');
    });

    it('says how long nobody was seen, in the largest unit', () => {
      assert.equal(inKorean({}), '접속 없음 · 2일째 지켜봄');
      assert.equal(inKorean({ watched: 5 * HOUR + 50 * MINUTE }), '접속 없음 · 5시간째 지켜봄');
      assert.equal(inEnglish({ watched: DAY }), 'No connections · watched for 1 day');
    });

    it('does not call a server unused before it was watched for ten minutes', () => {
      assert.equal(inKorean({ watched: 10 * MINUTE - 1 }), '접속 지켜보는 중');
      assert.equal(inKorean({ watched: 10 * MINUTE }), '접속 없음 · 10분째 지켜봄');
    });

    it('takes a clock set back since then as no time at all', () => {
      assert.equal(inKorean({ idle: -HOUR }), '마지막 접속 0초 전');
      assert.equal(inKorean({ watched: -HOUR }), '접속 지켜보는 중');
    });
  });

  describe('connectionCellText', () => {
    it('never shows an absence without how long it was watched', () => {
      assert.deepEqual([cell({ count: 2 }), cell({ idle: 3 * MINUTE }), cell({}), cell({ watched: MINUTE })], ['2', '3분 전', '없음 · 2일', '–']);
    });
  });

  describe('connectionRank', () => {
    it('orders from the longest unused to the most connected', () => {
      const longUnused = record({ watched: 2 * DAY });
      const usedToday = record({ idle: 3 * HOUR, watched: 9 * DAY });
      const justMet = record({ watched: MINUTE });
      const oneClient = record({ count: 1 });
      const threeClients = record({ count: 3 });

      const ordered = [threeClients, justMet, longUnused, oneClient, usedToday].sort(
        (left, right) => connectionRank(left, SAMPLED_AT_MS) - connectionRank(right, SAMPLED_AT_MS),
      );

      assert.deepEqual(ordered, [longUnused, usedToday, justMet, oneClient, threeClients]);
    });
  });

  describe('mergeConnections', () => {
    it('is nothing for a Preset without a server', () => {
      assert.equal(mergeConnections([]), null);
    });

    it('adds up the servers and claims only the shortest watch', () => {
      assert.deepEqual(mergeConnections([record({ count: 1, watched: DAY }), record({ count: 2, watched: HOUR })]), record({ count: 3, watched: HOUR }));
      assert.deepEqual(mergeConnections([record({ idle: HOUR }), record({ idle: MINUTE }), record({})]), record({ idle: MINUTE }));
    });
  });
});
