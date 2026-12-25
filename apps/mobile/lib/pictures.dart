import 'dart:typed_data';

/// Pictures by their ids. When they take more than [most] bytes, those not
/// looked at for the longest go. The newest [least] always stay, and so does
/// what was looked at a moment ago: it may be on screen.
class Pictures {
  Pictures({
    this.most = 96 * 1024 * 1024,
    this.least = 40,
    this.moment = const Duration(seconds: 10),
  });

  final int most;
  final int least;
  final Duration moment;

  /// With when each was looked at last, longest ago first.
  final _kept = <String, (Uint8List, DateTime)>{};
  int _bytes = 0;

  Uint8List? operator [](String id) {
    final picture = _kept.remove(id)?.$1;
    if (picture != null) _kept[id] = (picture, DateTime.now());
    return picture;
  }

  /// Keeps a picture, and returns the ids of those that went.
  List<String> add(String id, Uint8List picture) {
    _drop(id);
    _kept[id] = (picture, DateTime.now());
    _bytes += picture.length;
    final before = DateTime.now().subtract(moment);
    final gone = <String>[];
    while (_bytes > most && _kept.length > least) {
      final MapEntry(key: oldest, value: (_, looked)) = _kept.entries.first;
      if (looked.isAfter(before)) break;
      _drop(oldest);
      gone.add(oldest);
    }
    return gone;
  }

  void _drop(String id) => _bytes -= _kept.remove(id)?.$1.length ?? 0;

  void clear() {
    _kept.clear();
    _bytes = 0;
  }
}
