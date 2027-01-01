import 'package:material_ui/material_ui.dart';

/// A day as it is kept: 2026-12-25.
String dayCode(DateTime day) =>
    '${day.year}-${'${day.month}'.padLeft(2, '0')}-${'${day.day}'.padLeft(2, '0')}';

/// Today, tomorrow, or the date of a [day] such as 2026-12-25.
String dayName(BuildContext context, String day) {
  final now = DateTime.now();
  return switch (day) {
    _ when day == dayCode(now) => 'today',
    _ when day == dayCode(DateTime(now.year, now.month, now.day + 1)) => 'tomorrow',
    _ => MaterialLocalizations.of(context).formatMediumDate(DateTime.parse(day)),
  };
}

/// The time it is now where the clock is [ahead] of UTC by so many seconds.
String clockOf(BuildContext context, int ahead) =>
    MaterialLocalizations.of(context).formatTimeOfDay(
      .fromDateTime(DateTime.timestamp().add(Duration(seconds: ahead))),
      alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context),
    );

/// Words for a moment given in milliseconds since 1970, in the phone's own
/// time zone and clock format.
extension type const Moment(int ms) {
  DateTime get _local => .fromMillisecondsSinceEpoch(ms);

  bool sameDay(Moment other) => DateUtils.isSameDay(_local, other._local);

  /// 16:10, or 4:10 PM.
  String time(BuildContext context) => MaterialLocalizations.of(context).formatTimeOfDay(
    .fromDateTime(_local),
    alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context),
  );

  /// For something still to come: today at 16:10, tomorrow at 9:00, or
  /// Mon, Dec 21 at 9:00.
  String coming(BuildContext context) {
    final day = switch (_daysAgo) {
      0 => 'today',
      -1 => 'tomorrow',
      _ => MaterialLocalizations.of(context).formatMediumDate(_local),
    };
    return '$day at ${time(context)}';
  }

  /// For something that lasts until then: 16:10 today, otherwise as [coming].
  String until(BuildContext context) => _daysAgo == 0 ? time(context) : coming(context);

  /// Just now, 5 min ago, 3 hr ago, yesterday, or on Dec 21, 2026.
  String ago(BuildContext context) {
    final since = DateTime.now().difference(_local);
    return switch (since.inHours) {
      0 when since.inMinutes < 1 => 'just now',
      0 => '${since.inMinutes} min ago',
      < 24 => '${since.inHours} hr ago',
      < 48 => 'yesterday',
      _ => 'on ${date(context)}',
    };
  }

  /// Today, Yesterday, Mon, Dec 21, or Dec 21, 2024 long ago.
  String day(BuildContext context) => switch (_daysAgo) {
    0 => 'Today',
    1 => 'Yesterday',
    _ when _needsYear => date(context),
    _ => MaterialLocalizations.of(context).formatMediumDate(_local),
  };

  /// Dec 21, 2026.
  String date(BuildContext context) => MaterialLocalizations.of(context).formatShortDate(_local);

  /// The time today, otherwise the day, with its year when that is not clear.
  String short(BuildContext context) => switch (_daysAgo) {
    0 => time(context),
    1 => 'Yesterday',
    _ when _needsYear => date(context),
    _ => MaterialLocalizations.of(context).formatShortMonthDay(_local),
  };

  /// In January, December is the last one.
  bool get _needsYear => _local.year != DateTime.now().year && _daysAgo.abs() > 180;

  /// For something that ends then: the time today, otherwise the day.
  String end(BuildContext context) =>
      _daysAgo == 0 ? time(context) : MaterialLocalizations.of(context).formatMediumDate(_local);

  // In UTC, where every day has 24 hours.
  int get _daysAgo {
    final now = DateTime.now();
    final then = _local;
    return DateTime.utc(
      now.year,
      now.month,
      now.day,
    ).difference(.utc(then.year, then.month, then.day)).inDays;
  }
}
