from yt_dlp.extractor.soundcloud import SoundcloudBaseIE as _SoundcloudBaseIE


class LunoraCatalogIE(_SoundcloudBaseIE):
    """Fetch one page of public track metadata without resolving media URLs."""

    _VALID_URL = r'lunora:(?P<mode>related|tracks):(?P<id>[0-9]+(?:,[0-9]+)*)$'

    def _real_extract(self, url):
        mode, ids = self._match_valid_url(url).group('mode', 'id')
        entries = []

        def append_tracks(rows, seed=None):
            for track in rows:
                if not isinstance(track, dict) or not track.get('id') or not track.get('title'):
                    continue
                if mode == 'related' and (track.get('policy') == 'BLOCK' or track.get('streamable') is False):
                    continue
                track_id = str(track['id'])
                entries.append(self.url_result(
                    self._API_V2_BASE + 'tracks/' + track_id, 'Soundcloud', track_id, track['title'],
                    uploader=(track.get('user') or {}).get('username'), thumbnail=track.get('artwork_url'),
                    duration=(track.get('duration') or 0) / 1000, lunora_seed=seed))

        if mode == 'tracks':
            rows = self._call_api(self._API_V2_BASE + 'tracks', ids, query={'ids': ids}, headers=self._HEADERS)
            append_tracks(rows if isinstance(rows, list) else rows.get('collection', []))
        else:
            for seed in ids.split(',')[:3]:
                page = self._call_api(self._API_V2_BASE + 'tracks/' + seed + '/related', seed,
                                      query={'limit': 16, 'linked_partitioning': 1}, headers=self._HEADERS,
                                      fatal=False)
                if page:
                    append_tracks((page if isinstance(page, list) else page.get('collection', []))[:16], seed)
        return self.playlist_result(entries, ids)
