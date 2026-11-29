/**
 * Copyright (c) 2014-present AkiVer (MIT License)
 * Adapted from akiver/cs-demo-manager (MIT) @ b0d3258
 * 上游路径：src/common/video/sequences/build-players-event-sequences.ts
 * 已剥离：csdm/node/settings/settings 的 VideoSettings 换成本地 CsdmSequenceSettings（../settings.ts）；
 *   csdm/common/types/counter-strike 的 WeaponName 枚举降级为 string；csdm/common/array/last-array-item
 *   在本文件内联等价实现。逻辑与上游一致：相邻事件过近时合并进上一条序列，超过 10 秒才各自成段。
 */
import type { Sequence } from '../types/sequence.ts';
import type { Match } from '../types/match.ts';
import { PlayerSequenceEvent } from '../types/player-sequence-event.ts';
import { Perspective } from '../types/perspective.ts';
import type { Kill } from '../types/kill.ts';
import type { CsdmSequenceSettings } from '../settings.ts';
import { buildPlayersOptions } from './build-players-options.ts';

type PlayerEventType = typeof PlayerSequenceEvent.Kills | typeof PlayerSequenceEvent.Deaths;

type Options = {
  event: PlayerEventType;
  match: Match;
  steamIds: string[];
  rounds: number[];
  perspective: Perspective;
  weapons: string[];
  settings: CsdmSequenceSettings;
  startSecondsBeforeEvent: number;
  endSecondsAfterEvent: number;
  firstSequenceNumber: number;
  // Steam IDs of the players whose voices must be heard, falls back to the "player voices" setting when undefined.
  voiceSteamIds?: string[];
};

function lastArrayItem<Type>(array: Type[]): Type {
  if (array.length === 0) {
    throw new Error('Array is empty');
  }

  return array.at(-1) as Type;
}

function getSteamIdToFocus(
  kill: Kill,
  steamIdKey: 'killerSteamId' | 'victimSteamId',
  event: PlayerEventType,
  perspective: Perspective,
) {
  let cameraFocusSteamId = kill[steamIdKey];
  if (event === PlayerSequenceEvent.Kills && perspective === Perspective.Enemy && kill.victimSteamId) {
    cameraFocusSteamId = kill.victimSteamId;
  } else if (event === PlayerSequenceEvent.Deaths && perspective === Perspective.Enemy && kill.killerSteamId) {
    cameraFocusSteamId = kill.killerSteamId;
  }

  return cameraFocusSteamId;
}

export function buildPlayersEventSequences({
  event,
  match,
  steamIds,
  rounds,
  perspective,
  weapons,
  settings,
  startSecondsBeforeEvent,
  endSecondsAfterEvent,
  firstSequenceNumber,
  voiceSteamIds,
}: Options) {
  const steamIdKey = event === PlayerSequenceEvent.Kills ? 'killerSteamId' : 'victimSteamId';
  let playerEvents = match.kills.filter((kill) => {
    if (rounds.length > 0 && !rounds.includes(kill.roundNumber)) {
      return false;
    }
    return steamIds.includes(kill[steamIdKey]);
  });
  if (weapons.length > 0) {
    playerEvents = playerEvents.filter((kill) => {
      return weapons.includes(kill.weaponName);
    });
  }

  if (playerEvents.length === 0) {
    return [];
  }

  const minimumSecondsBetweenTwoEvents = 2;
  const maxSecondsBetweenEvents = 10;

  const playersOptions = buildPlayersOptions({
    players: match.players,
    highlightedSteamIds: steamIds,
    voiceSteamIds,
    playerVoicesEnabled: settings.playerVoicesEnabled,
  });
  const playerVoicesEnabled = playersOptions.some((options) => options.isVoiceEnabled);
  const sequences: Sequence[] = [];
  const ticksRequiredBetweenTwoSequences = Math.round(match.tickrate * minimumSecondsBetweenTwoEvents);
  const additionalTicksBeforeEvent = Math.round(match.tickrate * startSecondsBeforeEvent);
  const additionalTicksAfterEvent = Math.round(match.tickrate * endSecondsAfterEvent);
  const maxTicksBetweenEvents = Math.round(match.tickrate * maxSecondsBetweenEvents);

  for (const [index, kill] of playerEvents.entries()) {
    const steamIdToFocus = getSteamIdToFocus(kill, steamIdKey, event, perspective);
    const sequenceStartTick = Math.max(1, kill.tick - additionalTicksBeforeEvent);
    let sequenceEndTick = Math.min(match.tickCount, kill.tick + additionalTicksAfterEvent);
    const nextKill = index < playerEvents.length - 1 ? playerEvents[index + 1] : undefined;
    if (nextKill !== undefined) {
      const isNextKillTooClose = kill.tick + maxTicksBetweenEvents >= nextKill.tick;
      if (isNextKillTooClose) {
        sequenceEndTick = Math.min(match.tickCount, nextKill.tick + additionalTicksAfterEvent);
      }
    }

    const previousSequence = sequences.length > 0 ? lastArrayItem(sequences) : undefined;
    if (previousSequence !== undefined) {
      const areSequencesOverlapping = previousSequence.endTick + ticksRequiredBetweenTwoSequences >= sequenceStartTick;
      if (areSequencesOverlapping) {
        previousSequence.endTick = sequenceEndTick;
        // add camera focus at the midpoint between the previous and current kill events to the previous sequence
        const cameraFocusSteamId = getSteamIdToFocus(kill, steamIdKey, event, perspective);
        const previousKill = playerEvents[index - 1];
        if (previousKill !== undefined) {
          const previousKillTick = previousKill.tick;
          const midpointTick = Math.round((previousKillTick + kill.tick) / 2);
          previousSequence.playerCameras.push({
            tick: midpointTick,
            playerSteamId: cameraFocusSteamId,
            playerName: match.players.find((player) => player.steamId === cameraFocusSteamId)?.name ?? '',
          });
        }
        continue;
      }
    }

    sequences.push({
      number: firstSequenceNumber + sequences.length,
      startTick: sequenceStartTick,
      endTick: sequenceEndTick,
      showOnlyDeathNotices: settings.showOnlyDeathNotices,
      deathNoticesDuration: settings.deathNoticesDuration,
      showXRay: settings.showXRay,
      showAssists: settings.showAssists,
      recordAudio: settings.recordAudio,
      playerVoicesEnabled,
      playersOptions,
      playerCameras: [
        {
          tick: sequenceStartTick,
          playerSteamId: steamIdToFocus,
          playerName: match.players.find((player) => player.steamId === steamIdToFocus)?.name ?? '',
        },
      ],
      cameras: [],
    });
  }

  return sequences;
}
