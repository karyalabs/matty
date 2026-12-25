// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint, type=warning, deprecated_member_use, deprecated_member_use_from_same_package
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'suggestions.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$SuggestionMark {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SuggestionMark);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'SuggestionMark()';
}


}

/// @nodoc
class $SuggestionMarkCopyWith<$Res>  {
$SuggestionMarkCopyWith(SuggestionMark _, $Res Function(SuggestionMark) __);
}


/// Adds pattern-matching-related methods to [SuggestionMark].
extension SuggestionMarkPatterns on SuggestionMark {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( SuggestionMark_Person value)?  person,TResult Function( SuggestionMark_Group value)?  group,TResult Function( SuggestionMark_Channel value)?  channel,TResult Function( SuggestionMark_Day value)?  day,TResult Function( SuggestionMark_Emoji value)?  emoji,required TResult orElse(),}){
final _that = this;
switch (_that) {
case SuggestionMark_Person() when person != null:
return person(_that);case SuggestionMark_Group() when group != null:
return group(_that);case SuggestionMark_Channel() when channel != null:
return channel(_that);case SuggestionMark_Day() when day != null:
return day(_that);case SuggestionMark_Emoji() when emoji != null:
return emoji(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( SuggestionMark_Person value)  person,required TResult Function( SuggestionMark_Group value)  group,required TResult Function( SuggestionMark_Channel value)  channel,required TResult Function( SuggestionMark_Day value)  day,required TResult Function( SuggestionMark_Emoji value)  emoji,}){
final _that = this;
switch (_that) {
case SuggestionMark_Person():
return person(_that);case SuggestionMark_Group():
return group(_that);case SuggestionMark_Channel():
return channel(_that);case SuggestionMark_Day():
return day(_that);case SuggestionMark_Emoji():
return emoji(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( SuggestionMark_Person value)?  person,TResult? Function( SuggestionMark_Group value)?  group,TResult? Function( SuggestionMark_Channel value)?  channel,TResult? Function( SuggestionMark_Day value)?  day,TResult? Function( SuggestionMark_Emoji value)?  emoji,}){
final _that = this;
switch (_that) {
case SuggestionMark_Person() when person != null:
return person(_that);case SuggestionMark_Group() when group != null:
return group(_that);case SuggestionMark_Channel() when channel != null:
return channel(_that);case SuggestionMark_Day() when day != null:
return day(_that);case SuggestionMark_Emoji() when emoji != null:
return emoji(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String userId,  Presence? presence)?  person,TResult Function()?  group,TResult Function( bool private)?  channel,TResult Function()?  day,TResult Function( String name,  String emoji)?  emoji,required TResult orElse(),}) {final _that = this;
switch (_that) {
case SuggestionMark_Person() when person != null:
return person(_that.userId,_that.presence);case SuggestionMark_Group() when group != null:
return group();case SuggestionMark_Channel() when channel != null:
return channel(_that.private);case SuggestionMark_Day() when day != null:
return day();case SuggestionMark_Emoji() when emoji != null:
return emoji(_that.name,_that.emoji);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String userId,  Presence? presence)  person,required TResult Function()  group,required TResult Function( bool private)  channel,required TResult Function()  day,required TResult Function( String name,  String emoji)  emoji,}) {final _that = this;
switch (_that) {
case SuggestionMark_Person():
return person(_that.userId,_that.presence);case SuggestionMark_Group():
return group();case SuggestionMark_Channel():
return channel(_that.private);case SuggestionMark_Day():
return day();case SuggestionMark_Emoji():
return emoji(_that.name,_that.emoji);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String userId,  Presence? presence)?  person,TResult? Function()?  group,TResult? Function( bool private)?  channel,TResult? Function()?  day,TResult? Function( String name,  String emoji)?  emoji,}) {final _that = this;
switch (_that) {
case SuggestionMark_Person() when person != null:
return person(_that.userId,_that.presence);case SuggestionMark_Group() when group != null:
return group();case SuggestionMark_Channel() when channel != null:
return channel(_that.private);case SuggestionMark_Day() when day != null:
return day();case SuggestionMark_Emoji() when emoji != null:
return emoji(_that.name,_that.emoji);case _:
  return null;

}
}

}

/// @nodoc


class SuggestionMark_Person extends SuggestionMark {
  const SuggestionMark_Person({required this.userId, this.presence}): super._();
  

/// Their id, for their picture.
 final  String userId;
/// Whether they are online, when known.
 final  Presence? presence;

/// Create a copy of SuggestionMark
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$SuggestionMark_PersonCopyWith<SuggestionMark_Person> get copyWith => _$SuggestionMark_PersonCopyWithImpl<SuggestionMark_Person>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SuggestionMark_Person&&(identical(other.userId, userId) || other.userId == userId)&&(identical(other.presence, presence) || other.presence == presence));
}


@override
int get hashCode {
    return Object.hash(runtimeType,userId,presence);
}

@override
String toString() {
    return 'SuggestionMark.person(userId: $userId, presence: $presence)';
}


}

/// @nodoc
abstract mixin class $SuggestionMark_PersonCopyWith<$Res> implements $SuggestionMarkCopyWith<$Res> {
  factory $SuggestionMark_PersonCopyWith(SuggestionMark_Person value, $Res Function(SuggestionMark_Person) _then) = _$SuggestionMark_PersonCopyWithImpl;
@useResult
$Res call({
 String userId, Presence? presence
});




}
/// @nodoc
class _$SuggestionMark_PersonCopyWithImpl<$Res>
    implements $SuggestionMark_PersonCopyWith<$Res> {
  _$SuggestionMark_PersonCopyWithImpl(this._self, this._then);

  final SuggestionMark_Person _self;
  final $Res Function(SuggestionMark_Person) _then;

/// Create a copy of SuggestionMark
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? userId = null,Object? presence = freezed,}) {
  return _then(SuggestionMark_Person(
userId: null == userId ? _self.userId : userId // ignore: cast_nullable_to_non_nullable
as String,presence: freezed == presence ? _self.presence : presence // ignore: cast_nullable_to_non_nullable
as Presence?,
  ));
}


}

/// @nodoc


class SuggestionMark_Group extends SuggestionMark {
  const SuggestionMark_Group(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SuggestionMark_Group);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'SuggestionMark.group()';
}


}




/// @nodoc


class SuggestionMark_Channel extends SuggestionMark {
  const SuggestionMark_Channel({required this.private}): super._();
  

/// Only those who were added see it.
 final  bool private;

/// Create a copy of SuggestionMark
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$SuggestionMark_ChannelCopyWith<SuggestionMark_Channel> get copyWith => _$SuggestionMark_ChannelCopyWithImpl<SuggestionMark_Channel>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SuggestionMark_Channel&&(identical(other.private, private) || other.private == private));
}


@override
int get hashCode {
    return Object.hash(runtimeType,private);
}

@override
String toString() {
    return 'SuggestionMark.channel(private: $private)';
}


}

/// @nodoc
abstract mixin class $SuggestionMark_ChannelCopyWith<$Res> implements $SuggestionMarkCopyWith<$Res> {
  factory $SuggestionMark_ChannelCopyWith(SuggestionMark_Channel value, $Res Function(SuggestionMark_Channel) _then) = _$SuggestionMark_ChannelCopyWithImpl;
@useResult
$Res call({
 bool private
});




}
/// @nodoc
class _$SuggestionMark_ChannelCopyWithImpl<$Res>
    implements $SuggestionMark_ChannelCopyWith<$Res> {
  _$SuggestionMark_ChannelCopyWithImpl(this._self, this._then);

  final SuggestionMark_Channel _self;
  final $Res Function(SuggestionMark_Channel) _then;

/// Create a copy of SuggestionMark
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? private = null,}) {
  return _then(SuggestionMark_Channel(
private: null == private ? _self.private : private // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class SuggestionMark_Day extends SuggestionMark {
  const SuggestionMark_Day(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SuggestionMark_Day);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'SuggestionMark.day()';
}


}




/// @nodoc


class SuggestionMark_Emoji extends SuggestionMark {
  const SuggestionMark_Emoji({required this.name, required this.emoji}): super._();
  

/// Its name.
 final  String name;
/// The character, or empty for one of the server's own.
 final  String emoji;

/// Create a copy of SuggestionMark
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$SuggestionMark_EmojiCopyWith<SuggestionMark_Emoji> get copyWith => _$SuggestionMark_EmojiCopyWithImpl<SuggestionMark_Emoji>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SuggestionMark_Emoji&&(identical(other.name, name) || other.name == name)&&(identical(other.emoji, emoji) || other.emoji == emoji));
}


@override
int get hashCode {
    return Object.hash(runtimeType,name,emoji);
}

@override
String toString() {
    return 'SuggestionMark.emoji(name: $name, emoji: $emoji)';
}


}

/// @nodoc
abstract mixin class $SuggestionMark_EmojiCopyWith<$Res> implements $SuggestionMarkCopyWith<$Res> {
  factory $SuggestionMark_EmojiCopyWith(SuggestionMark_Emoji value, $Res Function(SuggestionMark_Emoji) _then) = _$SuggestionMark_EmojiCopyWithImpl;
@useResult
$Res call({
 String name, String emoji
});




}
/// @nodoc
class _$SuggestionMark_EmojiCopyWithImpl<$Res>
    implements $SuggestionMark_EmojiCopyWith<$Res> {
  _$SuggestionMark_EmojiCopyWithImpl(this._self, this._then);

  final SuggestionMark_Emoji _self;
  final $Res Function(SuggestionMark_Emoji) _then;

/// Create a copy of SuggestionMark
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? name = null,Object? emoji = null,}) {
  return _then(SuggestionMark_Emoji(
name: null == name ? _self.name : name // ignore: cast_nullable_to_non_nullable
as String,emoji: null == emoji ? _self.emoji : emoji // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

// dart format on
