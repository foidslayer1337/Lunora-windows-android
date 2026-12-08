import re
from urllib.parse import unquote
from yt_dlp.extractor.soundcloud import SoundcloudBaseIE as _SoundcloudBaseIE


class LunoraCatalogIE(_SoundcloudBaseIE):
    """Read public catalog metadata without resolving media URLs."""

    _VALID_URL = r'lunora:(?P<mode>related|discovery|tracks|search):(?P<id>.+)$'

    def _real_extract(self, url):
        mode, value = self._match_valid_url(url).group('mode', 'id')
        entries = []

        def append_tracks(rows, seed=None):
            for track in rows:
                if not isinstance(track, dict) or not track.get('id') or not track.get('title'):
                    continue
                if (seed or mode == 'search') and (track.get('policy') == 'BLOCK' or track.get('streamable') is False):
                    continue
                track_id = str(track['id'])
                publisher = track.get('publisher_metadata') or {}
                tags = [quoted or word for quoted, word in re.findall(r'"([^"]+)"|([^\s"]+)', track.get('tag_list') or '')]
                entries.append(self.url_result(
                    self._API_V2_BASE + 'tracks/' + track_id, 'Soundcloud', track_id, track['title'],
                    uploader=publisher.get('artist') or (track.get('user') or {}).get('username'),
                    thumbnail=track.get('artwork_url'), duration=(track.get('duration') or 0) / 1000,
                    lunora_seed=seed, lunora_genre=track.get('genre'), lunora_tags=tags[:18],
                    lunora_bpm=track.get('bpm') or publisher.get('bpm'), lunora_wave=track.get('waveform_url')))

        if mode == 'search':
            page = self._call_api(self._API_V2_BASE + 'search/tracks', 'search',
                                  query={'q': unquote(value), 'limit': 12}, headers=self._HEADERS)
            append_tracks(page.get('collection', [])[:12])
        elif mode in ('tracks', 'discovery'):
            rows = self._call_api(self._API_V2_BASE + 'tracks', value, query={'ids': value}, headers=self._HEADERS)
            append_tracks(rows if isinstance(rows, list) else rows.get('collection', []))
        if mode in ('related', 'discovery'):
            for seed in value.split(',')[:3]:
                page = self._call_api(self._API_V2_BASE + 'tracks/' + seed + '/related', seed,
                                      query={'limit': 16, 'linked_partitioning': 1}, headers=self._HEADERS,
                                      fatal=False)
                if page:
                    append_tracks((page if isinstance(page, list) else page.get('collection', []))[:16], seed)
        return self.playlist_result(entries, value)
