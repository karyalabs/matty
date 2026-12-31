// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint, type=warning, deprecated_member_use, deprecated_member_use_from_same_package
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'layout.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$Part {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Part);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'Part()';
}


}

/// @nodoc
class $PartCopyWith<$Res>  {
$PartCopyWith(Part _, $Res Function(Part) __);
}


/// Adds pattern-matching-related methods to [Part].
extension PartPatterns on Part {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( Part_Text value)?  text,TResult Function( Part_Facts value)?  facts,TResult Function( Part_Picture value)?  picture,TResult Function( Part_Line value)?  line,TResult Function( Part_Action value)?  action,TResult Function( Part_Group value)?  group,TResult Function( Part_Fold value)?  fold,TResult Function( Part_Columns value)?  columns,required TResult orElse(),}){
final _that = this;
switch (_that) {
case Part_Text() when text != null:
return text(_that);case Part_Facts() when facts != null:
return facts(_that);case Part_Picture() when picture != null:
return picture(_that);case Part_Line() when line != null:
return line(_that);case Part_Action() when action != null:
return action(_that);case Part_Group() when group != null:
return group(_that);case Part_Fold() when fold != null:
return fold(_that);case Part_Columns() when columns != null:
return columns(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( Part_Text value)  text,required TResult Function( Part_Facts value)  facts,required TResult Function( Part_Picture value)  picture,required TResult Function( Part_Line value)  line,required TResult Function( Part_Action value)  action,required TResult Function( Part_Group value)  group,required TResult Function( Part_Fold value)  fold,required TResult Function( Part_Columns value)  columns,}){
final _that = this;
switch (_that) {
case Part_Text():
return text(_that);case Part_Facts():
return facts(_that);case Part_Picture():
return picture(_that);case Part_Line():
return line(_that);case Part_Action():
return action(_that);case Part_Group():
return group(_that);case Part_Fold():
return fold(_that);case Part_Columns():
return columns(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( Part_Text value)?  text,TResult? Function( Part_Facts value)?  facts,TResult? Function( Part_Picture value)?  picture,TResult? Function( Part_Line value)?  line,TResult? Function( Part_Action value)?  action,TResult? Function( Part_Group value)?  group,TResult? Function( Part_Fold value)?  fold,TResult? Function( Part_Columns value)?  columns,}){
final _that = this;
switch (_that) {
case Part_Text() when text != null:
return text(_that);case Part_Facts() when facts != null:
return facts(_that);case Part_Picture() when picture != null:
return picture(_that);case Part_Line() when line != null:
return line(_that);case Part_Action() when action != null:
return action(_that);case Part_Group() when group != null:
return group(_that);case Part_Fold() when fold != null:
return fold(_that);case Part_Columns() when columns != null:
return columns(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( List<RichBlock> blocks,  bool quiet,  bool small)?  text,TResult Function( List<PartFact> facts)?  facts,TResult Function( ImageTile? image,  String about,  int width,  int height,  bool person,  Side side)?  picture,TResult Function()?  line,TResult Function( CardAction action)?  action,TResult Function( List<Part> parts,  bool across,  int gap,  bool border,  bool gray,  ActionLook? accent,  int? most)?  group,TResult Function( List<Part> heading,  List<Part> parts,  bool closed)?  fold,TResult Function( List<PartColumn> columns,  int gap)?  columns,required TResult orElse(),}) {final _that = this;
switch (_that) {
case Part_Text() when text != null:
return text(_that.blocks,_that.quiet,_that.small);case Part_Facts() when facts != null:
return facts(_that.facts);case Part_Picture() when picture != null:
return picture(_that.image,_that.about,_that.width,_that.height,_that.person,_that.side);case Part_Line() when line != null:
return line();case Part_Action() when action != null:
return action(_that.action);case Part_Group() when group != null:
return group(_that.parts,_that.across,_that.gap,_that.border,_that.gray,_that.accent,_that.most);case Part_Fold() when fold != null:
return fold(_that.heading,_that.parts,_that.closed);case Part_Columns() when columns != null:
return columns(_that.columns,_that.gap);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( List<RichBlock> blocks,  bool quiet,  bool small)  text,required TResult Function( List<PartFact> facts)  facts,required TResult Function( ImageTile? image,  String about,  int width,  int height,  bool person,  Side side)  picture,required TResult Function()  line,required TResult Function( CardAction action)  action,required TResult Function( List<Part> parts,  bool across,  int gap,  bool border,  bool gray,  ActionLook? accent,  int? most)  group,required TResult Function( List<Part> heading,  List<Part> parts,  bool closed)  fold,required TResult Function( List<PartColumn> columns,  int gap)  columns,}) {final _that = this;
switch (_that) {
case Part_Text():
return text(_that.blocks,_that.quiet,_that.small);case Part_Facts():
return facts(_that.facts);case Part_Picture():
return picture(_that.image,_that.about,_that.width,_that.height,_that.person,_that.side);case Part_Line():
return line();case Part_Action():
return action(_that.action);case Part_Group():
return group(_that.parts,_that.across,_that.gap,_that.border,_that.gray,_that.accent,_that.most);case Part_Fold():
return fold(_that.heading,_that.parts,_that.closed);case Part_Columns():
return columns(_that.columns,_that.gap);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( List<RichBlock> blocks,  bool quiet,  bool small)?  text,TResult? Function( List<PartFact> facts)?  facts,TResult? Function( ImageTile? image,  String about,  int width,  int height,  bool person,  Side side)?  picture,TResult? Function()?  line,TResult? Function( CardAction action)?  action,TResult? Function( List<Part> parts,  bool across,  int gap,  bool border,  bool gray,  ActionLook? accent,  int? most)?  group,TResult? Function( List<Part> heading,  List<Part> parts,  bool closed)?  fold,TResult? Function( List<PartColumn> columns,  int gap)?  columns,}) {final _that = this;
switch (_that) {
case Part_Text() when text != null:
return text(_that.blocks,_that.quiet,_that.small);case Part_Facts() when facts != null:
return facts(_that.facts);case Part_Picture() when picture != null:
return picture(_that.image,_that.about,_that.width,_that.height,_that.person,_that.side);case Part_Line() when line != null:
return line();case Part_Action() when action != null:
return action(_that.action);case Part_Group() when group != null:
return group(_that.parts,_that.across,_that.gap,_that.border,_that.gray,_that.accent,_that.most);case Part_Fold() when fold != null:
return fold(_that.heading,_that.parts,_that.closed);case Part_Columns() when columns != null:
return columns(_that.columns,_that.gap);case _:
  return null;

}
}

}

/// @nodoc


class Part_Text extends Part {
  const Part_Text({required  List<RichBlock> blocks, required this.quiet, required this.small}): _blocks = blocks,super._();
  

/// What it says.
 final  List<RichBlock> _blocks;
/// What it says.
 List<RichBlock> get blocks {
  if (_blocks is EqualUnmodifiableListView) return _blocks;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_blocks);
}

/// It is less important than the rest.
 final  bool quiet;
/// Its letters are smaller.
 final  bool small;

/// Create a copy of Part
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$Part_TextCopyWith<Part_Text> get copyWith => _$Part_TextCopyWithImpl<Part_Text>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Part_Text&&const DeepCollectionEquality().equals(other.blocks, _blocks)&&(identical(other.quiet, quiet) || other.quiet == quiet)&&(identical(other.small, small) || other.small == small));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_blocks),quiet,small);
}

@override
String toString() {
    return 'Part.text(blocks: $blocks, quiet: $quiet, small: $small)';
}


}

/// @nodoc
abstract mixin class $Part_TextCopyWith<$Res> implements $PartCopyWith<$Res> {
  factory $Part_TextCopyWith(Part_Text value, $Res Function(Part_Text) _then) = _$Part_TextCopyWithImpl;
@useResult
$Res call({
 List<RichBlock> blocks, bool quiet, bool small
});




}
/// @nodoc
class _$Part_TextCopyWithImpl<$Res>
    implements $Part_TextCopyWith<$Res> {
  _$Part_TextCopyWithImpl(this._self, this._then);

  final Part_Text _self;
  final $Res Function(Part_Text) _then;

/// Create a copy of Part
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? blocks = null,Object? quiet = null,Object? small = null,}) {
  return _then(Part_Text(
blocks: null == blocks ? _self._blocks : blocks // ignore: cast_nullable_to_non_nullable
as List<RichBlock>,quiet: null == quiet ? _self.quiet : quiet // ignore: cast_nullable_to_non_nullable
as bool,small: null == small ? _self.small : small // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class Part_Facts extends Part {
  const Part_Facts({required  List<PartFact> facts}): _facts = facts,super._();
  

/// They are never none.
 final  List<PartFact> _facts;
/// They are never none.
 List<PartFact> get facts {
  if (_facts is EqualUnmodifiableListView) return _facts;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_facts);
}


/// Create a copy of Part
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$Part_FactsCopyWith<Part_Facts> get copyWith => _$Part_FactsCopyWithImpl<Part_Facts>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Part_Facts&&const DeepCollectionEquality().equals(other.facts, _facts));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_facts));
}

@override
String toString() {
    return 'Part.facts(facts: $facts)';
}


}

/// @nodoc
abstract mixin class $Part_FactsCopyWith<$Res> implements $PartCopyWith<$Res> {
  factory $Part_FactsCopyWith(Part_Facts value, $Res Function(Part_Facts) _then) = _$Part_FactsCopyWithImpl;
@useResult
$Res call({
 List<PartFact> facts
});




}
/// @nodoc
class _$Part_FactsCopyWithImpl<$Res>
    implements $Part_FactsCopyWith<$Res> {
  _$Part_FactsCopyWithImpl(this._self, this._then);

  final Part_Facts _self;
  final $Res Function(Part_Facts) _then;

/// Create a copy of Part
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? facts = null,}) {
  return _then(Part_Facts(
facts: null == facts ? _self._facts : facts // ignore: cast_nullable_to_non_nullable
as List<PartFact>,
  ));
}


}

/// @nodoc


class Part_Picture extends Part {
  const Part_Picture({this.image, required this.about, required this.width, required this.height, required this.person, required this.side}): super._();
  

/// Null when the server could not see it.
 final  ImageTile? image;
/// What it shows, or empty.
 final  String about;
/// The most width it takes.
 final  int width;
/// The most height it takes.
 final  int height;
/// It is of a person, and is round.
 final  bool person;
/// Where it goes in its row.
 final  Side side;

/// Create a copy of Part
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$Part_PictureCopyWith<Part_Picture> get copyWith => _$Part_PictureCopyWithImpl<Part_Picture>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Part_Picture&&(identical(other.image, image) || other.image == image)&&(identical(other.about, about) || other.about == about)&&(identical(other.width, width) || other.width == width)&&(identical(other.height, height) || other.height == height)&&(identical(other.person, person) || other.person == person)&&(identical(other.side, side) || other.side == side));
}


@override
int get hashCode {
    return Object.hash(runtimeType,image,about,width,height,person,side);
}

@override
String toString() {
    return 'Part.picture(image: $image, about: $about, width: $width, height: $height, person: $person, side: $side)';
}


}

/// @nodoc
abstract mixin class $Part_PictureCopyWith<$Res> implements $PartCopyWith<$Res> {
  factory $Part_PictureCopyWith(Part_Picture value, $Res Function(Part_Picture) _then) = _$Part_PictureCopyWithImpl;
@useResult
$Res call({
 ImageTile? image, String about, int width, int height, bool person, Side side
});




}
/// @nodoc
class _$Part_PictureCopyWithImpl<$Res>
    implements $Part_PictureCopyWith<$Res> {
  _$Part_PictureCopyWithImpl(this._self, this._then);

  final Part_Picture _self;
  final $Res Function(Part_Picture) _then;

/// Create a copy of Part
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? image = freezed,Object? about = null,Object? width = null,Object? height = null,Object? person = null,Object? side = null,}) {
  return _then(Part_Picture(
image: freezed == image ? _self.image : image // ignore: cast_nullable_to_non_nullable
as ImageTile?,about: null == about ? _self.about : about // ignore: cast_nullable_to_non_nullable
as String,width: null == width ? _self.width : width // ignore: cast_nullable_to_non_nullable
as int,height: null == height ? _self.height : height // ignore: cast_nullable_to_non_nullable
as int,person: null == person ? _self.person : person // ignore: cast_nullable_to_non_nullable
as bool,side: null == side ? _self.side : side // ignore: cast_nullable_to_non_nullable
as Side,
  ));
}


}

/// @nodoc


class Part_Line extends Part {
  const Part_Line(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Part_Line);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'Part.line()';
}


}




/// @nodoc


class Part_Action extends Part {
  const Part_Action({required this.action}): super._();
  

/// It has a `query`.
 final  CardAction action;

/// Create a copy of Part
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$Part_ActionCopyWith<Part_Action> get copyWith => _$Part_ActionCopyWithImpl<Part_Action>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Part_Action&&(identical(other.action, action) || other.action == action));
}


@override
int get hashCode {
    return Object.hash(runtimeType,action);
}

@override
String toString() {
    return 'Part.action(action: $action)';
}


}

/// @nodoc
abstract mixin class $Part_ActionCopyWith<$Res> implements $PartCopyWith<$Res> {
  factory $Part_ActionCopyWith(Part_Action value, $Res Function(Part_Action) _then) = _$Part_ActionCopyWithImpl;
@useResult
$Res call({
 CardAction action
});




}
/// @nodoc
class _$Part_ActionCopyWithImpl<$Res>
    implements $Part_ActionCopyWith<$Res> {
  _$Part_ActionCopyWithImpl(this._self, this._then);

  final Part_Action _self;
  final $Res Function(Part_Action) _then;

/// Create a copy of Part
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? action = null,}) {
  return _then(Part_Action(
action: null == action ? _self.action : action // ignore: cast_nullable_to_non_nullable
as CardAction,
  ));
}


}

/// @nodoc


class Part_Group extends Part {
  const Part_Group({required  List<Part> parts, required this.across, required this.gap, required this.border, required this.gray, this.accent, this.most}): _parts = parts,super._();
  

/// The parts.
 final  List<Part> _parts;
/// The parts.
 List<Part> get parts {
  if (_parts is EqualUnmodifiableListView) return _parts;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_parts);
}

/// They go next to each other as long as there is room.
 final  bool across;
/// The space between them.
 final  int gap;
/// A line goes around it.
 final  bool border;
/// It is gray.
 final  bool gray;
/// How the line at its side looks.
 final  ActionLook? accent;
/// The most height it takes until the user opens it.
 final  int? most;

/// Create a copy of Part
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$Part_GroupCopyWith<Part_Group> get copyWith => _$Part_GroupCopyWithImpl<Part_Group>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Part_Group&&const DeepCollectionEquality().equals(other.parts, _parts)&&(identical(other.across, across) || other.across == across)&&(identical(other.gap, gap) || other.gap == gap)&&(identical(other.border, border) || other.border == border)&&(identical(other.gray, gray) || other.gray == gray)&&(identical(other.accent, accent) || other.accent == accent)&&(identical(other.most, most) || other.most == most));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_parts),across,gap,border,gray,accent,most);
}

@override
String toString() {
    return 'Part.group(parts: $parts, across: $across, gap: $gap, border: $border, gray: $gray, accent: $accent, most: $most)';
}


}

/// @nodoc
abstract mixin class $Part_GroupCopyWith<$Res> implements $PartCopyWith<$Res> {
  factory $Part_GroupCopyWith(Part_Group value, $Res Function(Part_Group) _then) = _$Part_GroupCopyWithImpl;
@useResult
$Res call({
 List<Part> parts, bool across, int gap, bool border, bool gray, ActionLook? accent, int? most
});


$ActionLookCopyWith<$Res>? get accent;

}
/// @nodoc
class _$Part_GroupCopyWithImpl<$Res>
    implements $Part_GroupCopyWith<$Res> {
  _$Part_GroupCopyWithImpl(this._self, this._then);

  final Part_Group _self;
  final $Res Function(Part_Group) _then;

/// Create a copy of Part
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? parts = null,Object? across = null,Object? gap = null,Object? border = null,Object? gray = null,Object? accent = freezed,Object? most = freezed,}) {
  return _then(Part_Group(
parts: null == parts ? _self._parts : parts // ignore: cast_nullable_to_non_nullable
as List<Part>,across: null == across ? _self.across : across // ignore: cast_nullable_to_non_nullable
as bool,gap: null == gap ? _self.gap : gap // ignore: cast_nullable_to_non_nullable
as int,border: null == border ? _self.border : border // ignore: cast_nullable_to_non_nullable
as bool,gray: null == gray ? _self.gray : gray // ignore: cast_nullable_to_non_nullable
as bool,accent: freezed == accent ? _self.accent : accent // ignore: cast_nullable_to_non_nullable
as ActionLook?,most: freezed == most ? _self.most : most // ignore: cast_nullable_to_non_nullable
as int?,
  ));
}

/// Create a copy of Part
/// with the given fields replaced by the non-null parameter values.
@override
@pragma('vm:prefer-inline')
$ActionLookCopyWith<$Res>? get accent {
    if (_self.accent == null) {
    return null;
  }

  return $ActionLookCopyWith<$Res>(_self.accent!, (value) {
    return _then(_self.copyWith(accent: value));
  });
}
}

/// @nodoc


class Part_Fold extends Part {
  const Part_Fold({required  List<Part> heading, required  List<Part> parts, required this.closed}): _heading = heading,_parts = parts,super._();
  

/// The heading.
 final  List<Part> _heading;
/// The heading.
 List<Part> get heading {
  if (_heading is EqualUnmodifiableListView) return _heading;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_heading);
}

/// The parts.
 final  List<Part> _parts;
/// The parts.
 List<Part> get parts {
  if (_parts is EqualUnmodifiableListView) return _parts;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_parts);
}

/// It starts closed.
 final  bool closed;

/// Create a copy of Part
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$Part_FoldCopyWith<Part_Fold> get copyWith => _$Part_FoldCopyWithImpl<Part_Fold>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Part_Fold&&const DeepCollectionEquality().equals(other.heading, _heading)&&const DeepCollectionEquality().equals(other.parts, _parts)&&(identical(other.closed, closed) || other.closed == closed));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_heading),const DeepCollectionEquality().hash(_parts),closed);
}

@override
String toString() {
    return 'Part.fold(heading: $heading, parts: $parts, closed: $closed)';
}


}

/// @nodoc
abstract mixin class $Part_FoldCopyWith<$Res> implements $PartCopyWith<$Res> {
  factory $Part_FoldCopyWith(Part_Fold value, $Res Function(Part_Fold) _then) = _$Part_FoldCopyWithImpl;
@useResult
$Res call({
 List<Part> heading, List<Part> parts, bool closed
});




}
/// @nodoc
class _$Part_FoldCopyWithImpl<$Res>
    implements $Part_FoldCopyWith<$Res> {
  _$Part_FoldCopyWithImpl(this._self, this._then);

  final Part_Fold _self;
  final $Res Function(Part_Fold) _then;

/// Create a copy of Part
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? heading = null,Object? parts = null,Object? closed = null,}) {
  return _then(Part_Fold(
heading: null == heading ? _self._heading : heading // ignore: cast_nullable_to_non_nullable
as List<Part>,parts: null == parts ? _self._parts : parts // ignore: cast_nullable_to_non_nullable
as List<Part>,closed: null == closed ? _self.closed : closed // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class Part_Columns extends Part {
  const Part_Columns({required  List<PartColumn> columns, required this.gap}): _columns = columns,super._();
  

/// The columns.
 final  List<PartColumn> _columns;
/// The columns.
 List<PartColumn> get columns {
  if (_columns is EqualUnmodifiableListView) return _columns;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_columns);
}

/// The space between them.
 final  int gap;

/// Create a copy of Part
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$Part_ColumnsCopyWith<Part_Columns> get copyWith => _$Part_ColumnsCopyWithImpl<Part_Columns>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Part_Columns&&const DeepCollectionEquality().equals(other.columns, _columns)&&(identical(other.gap, gap) || other.gap == gap));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_columns),gap);
}

@override
String toString() {
    return 'Part.columns(columns: $columns, gap: $gap)';
}


}

/// @nodoc
abstract mixin class $Part_ColumnsCopyWith<$Res> implements $PartCopyWith<$Res> {
  factory $Part_ColumnsCopyWith(Part_Columns value, $Res Function(Part_Columns) _then) = _$Part_ColumnsCopyWithImpl;
@useResult
$Res call({
 List<PartColumn> columns, int gap
});




}
/// @nodoc
class _$Part_ColumnsCopyWithImpl<$Res>
    implements $Part_ColumnsCopyWith<$Res> {
  _$Part_ColumnsCopyWithImpl(this._self, this._then);

  final Part_Columns _self;
  final $Res Function(Part_Columns) _then;

/// Create a copy of Part
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? columns = null,Object? gap = null,}) {
  return _then(Part_Columns(
columns: null == columns ? _self._columns : columns // ignore: cast_nullable_to_non_nullable
as List<PartColumn>,gap: null == gap ? _self.gap : gap // ignore: cast_nullable_to_non_nullable
as int,
  ));
}


}

// dart format on
