// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint, type=warning, deprecated_member_use, deprecated_member_use_from_same_package
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'integrations.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$ActionLook {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ActionLook);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ActionLook()';
}


}

/// @nodoc
class $ActionLookCopyWith<$Res>  {
$ActionLookCopyWith(ActionLook _, $Res Function(ActionLook) __);
}


/// Adds pattern-matching-related methods to [ActionLook].
extension ActionLookPatterns on ActionLook {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( ActionLook_Plain value)?  plain,TResult Function( ActionLook_Main value)?  main,TResult Function( ActionLook_Danger value)?  danger,TResult Function( ActionLook_Good value)?  good,TResult Function( ActionLook_Warning value)?  warning,TResult Function( ActionLook_Color value)?  color,required TResult orElse(),}){
final _that = this;
switch (_that) {
case ActionLook_Plain() when plain != null:
return plain(_that);case ActionLook_Main() when main != null:
return main(_that);case ActionLook_Danger() when danger != null:
return danger(_that);case ActionLook_Good() when good != null:
return good(_that);case ActionLook_Warning() when warning != null:
return warning(_that);case ActionLook_Color() when color != null:
return color(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( ActionLook_Plain value)  plain,required TResult Function( ActionLook_Main value)  main,required TResult Function( ActionLook_Danger value)  danger,required TResult Function( ActionLook_Good value)  good,required TResult Function( ActionLook_Warning value)  warning,required TResult Function( ActionLook_Color value)  color,}){
final _that = this;
switch (_that) {
case ActionLook_Plain():
return plain(_that);case ActionLook_Main():
return main(_that);case ActionLook_Danger():
return danger(_that);case ActionLook_Good():
return good(_that);case ActionLook_Warning():
return warning(_that);case ActionLook_Color():
return color(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( ActionLook_Plain value)?  plain,TResult? Function( ActionLook_Main value)?  main,TResult? Function( ActionLook_Danger value)?  danger,TResult? Function( ActionLook_Good value)?  good,TResult? Function( ActionLook_Warning value)?  warning,TResult? Function( ActionLook_Color value)?  color,}){
final _that = this;
switch (_that) {
case ActionLook_Plain() when plain != null:
return plain(_that);case ActionLook_Main() when main != null:
return main(_that);case ActionLook_Danger() when danger != null:
return danger(_that);case ActionLook_Good() when good != null:
return good(_that);case ActionLook_Warning() when warning != null:
return warning(_that);case ActionLook_Color() when color != null:
return color(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  plain,TResult Function()?  main,TResult Function()?  danger,TResult Function()?  good,TResult Function()?  warning,TResult Function( int rgb)?  color,required TResult orElse(),}) {final _that = this;
switch (_that) {
case ActionLook_Plain() when plain != null:
return plain();case ActionLook_Main() when main != null:
return main();case ActionLook_Danger() when danger != null:
return danger();case ActionLook_Good() when good != null:
return good();case ActionLook_Warning() when warning != null:
return warning();case ActionLook_Color() when color != null:
return color(_that.rgb);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  plain,required TResult Function()  main,required TResult Function()  danger,required TResult Function()  good,required TResult Function()  warning,required TResult Function( int rgb)  color,}) {final _that = this;
switch (_that) {
case ActionLook_Plain():
return plain();case ActionLook_Main():
return main();case ActionLook_Danger():
return danger();case ActionLook_Good():
return good();case ActionLook_Warning():
return warning();case ActionLook_Color():
return color(_that.rgb);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  plain,TResult? Function()?  main,TResult? Function()?  danger,TResult? Function()?  good,TResult? Function()?  warning,TResult? Function( int rgb)?  color,}) {final _that = this;
switch (_that) {
case ActionLook_Plain() when plain != null:
return plain();case ActionLook_Main() when main != null:
return main();case ActionLook_Danger() when danger != null:
return danger();case ActionLook_Good() when good != null:
return good();case ActionLook_Warning() when warning != null:
return warning();case ActionLook_Color() when color != null:
return color(_that.rgb);case _:
  return null;

}
}

}

/// @nodoc


class ActionLook_Plain extends ActionLook {
  const ActionLook_Plain(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ActionLook_Plain);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ActionLook.plain()';
}


}




/// @nodoc


class ActionLook_Main extends ActionLook {
  const ActionLook_Main(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ActionLook_Main);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ActionLook.main()';
}


}




/// @nodoc


class ActionLook_Danger extends ActionLook {
  const ActionLook_Danger(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ActionLook_Danger);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ActionLook.danger()';
}


}




/// @nodoc


class ActionLook_Good extends ActionLook {
  const ActionLook_Good(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ActionLook_Good);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ActionLook.good()';
}


}




/// @nodoc


class ActionLook_Warning extends ActionLook {
  const ActionLook_Warning(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ActionLook_Warning);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ActionLook.warning()';
}


}




/// @nodoc


class ActionLook_Color extends ActionLook {
  const ActionLook_Color({required this.rgb}): super._();
  

/// As `0xRRGGBB`.
 final  int rgb;

/// Create a copy of ActionLook
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ActionLook_ColorCopyWith<ActionLook_Color> get copyWith => _$ActionLook_ColorCopyWithImpl<ActionLook_Color>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ActionLook_Color&&(identical(other.rgb, rgb) || other.rgb == rgb));
}


@override
int get hashCode {
    return Object.hash(runtimeType,rgb);
}

@override
String toString() {
    return 'ActionLook.color(rgb: $rgb)';
}


}

/// @nodoc
abstract mixin class $ActionLook_ColorCopyWith<$Res> implements $ActionLookCopyWith<$Res> {
  factory $ActionLook_ColorCopyWith(ActionLook_Color value, $Res Function(ActionLook_Color) _then) = _$ActionLook_ColorCopyWithImpl;
@useResult
$Res call({
 int rgb
});




}
/// @nodoc
class _$ActionLook_ColorCopyWithImpl<$Res>
    implements $ActionLook_ColorCopyWith<$Res> {
  _$ActionLook_ColorCopyWithImpl(this._self, this._then);

  final ActionLook_Color _self;
  final $Res Function(ActionLook_Color) _then;

/// Create a copy of ActionLook
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? rgb = null,}) {
  return _then(ActionLook_Color(
rgb: null == rgb ? _self.rgb : rgb // ignore: cast_nullable_to_non_nullable
as int,
  ));
}


}

/// @nodoc
mixin _$FieldKind {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is FieldKind);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'FieldKind()';
}


}

/// @nodoc
class $FieldKindCopyWith<$Res>  {
$FieldKindCopyWith(FieldKind _, $Res Function(FieldKind) __);
}


/// Adds pattern-matching-related methods to [FieldKind].
extension FieldKindPatterns on FieldKind {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( FieldKind_Text value)?  text,TResult Function( FieldKind_Check value)?  check,TResult Function( FieldKind_Radio value)?  radio,TResult Function( FieldKind_Menu value)?  menu,TResult Function( FieldKind_Day value)?  day,TResult Function( FieldKind_Checks value)?  checks,TResult Function( FieldKind_Matrix value)?  matrix,TResult Function( FieldKind_Section value)?  section,TResult Function( FieldKind_Button value)?  button,TResult Function( FieldKind_Unknown value)?  unknown,required TResult orElse(),}){
final _that = this;
switch (_that) {
case FieldKind_Text() when text != null:
return text(_that);case FieldKind_Check() when check != null:
return check(_that);case FieldKind_Radio() when radio != null:
return radio(_that);case FieldKind_Menu() when menu != null:
return menu(_that);case FieldKind_Day() when day != null:
return day(_that);case FieldKind_Checks() when checks != null:
return checks(_that);case FieldKind_Matrix() when matrix != null:
return matrix(_that);case FieldKind_Section() when section != null:
return section(_that);case FieldKind_Button() when button != null:
return button(_that);case FieldKind_Unknown() when unknown != null:
return unknown(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( FieldKind_Text value)  text,required TResult Function( FieldKind_Check value)  check,required TResult Function( FieldKind_Radio value)  radio,required TResult Function( FieldKind_Menu value)  menu,required TResult Function( FieldKind_Day value)  day,required TResult Function( FieldKind_Checks value)  checks,required TResult Function( FieldKind_Matrix value)  matrix,required TResult Function( FieldKind_Section value)  section,required TResult Function( FieldKind_Button value)  button,required TResult Function( FieldKind_Unknown value)  unknown,}){
final _that = this;
switch (_that) {
case FieldKind_Text():
return text(_that);case FieldKind_Check():
return check(_that);case FieldKind_Radio():
return radio(_that);case FieldKind_Menu():
return menu(_that);case FieldKind_Day():
return day(_that);case FieldKind_Checks():
return checks(_that);case FieldKind_Matrix():
return matrix(_that);case FieldKind_Section():
return section(_that);case FieldKind_Button():
return button(_that);case FieldKind_Unknown():
return unknown(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( FieldKind_Text value)?  text,TResult? Function( FieldKind_Check value)?  check,TResult? Function( FieldKind_Radio value)?  radio,TResult? Function( FieldKind_Menu value)?  menu,TResult? Function( FieldKind_Day value)?  day,TResult? Function( FieldKind_Checks value)?  checks,TResult? Function( FieldKind_Matrix value)?  matrix,TResult? Function( FieldKind_Section value)?  section,TResult? Function( FieldKind_Button value)?  button,TResult? Function( FieldKind_Unknown value)?  unknown,}){
final _that = this;
switch (_that) {
case FieldKind_Text() when text != null:
return text(_that);case FieldKind_Check() when check != null:
return check(_that);case FieldKind_Radio() when radio != null:
return radio(_that);case FieldKind_Menu() when menu != null:
return menu(_that);case FieldKind_Day() when day != null:
return day(_that);case FieldKind_Checks() when checks != null:
return checks(_that);case FieldKind_Matrix() when matrix != null:
return matrix(_that);case FieldKind_Section() when section != null:
return section(_that);case FieldKind_Button() when button != null:
return button(_that);case FieldKind_Unknown() when unknown != null:
return unknown(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String start,  TextInput input,  bool long)?  text,TResult Function( bool start)?  check,TResult Function( ChoiceList list)?  radio,TResult Function( ChoiceList list,  bool many)?  menu,TResult Function( bool withTime,  String start,  String first,  String last,  int step,  String zone)?  day,TResult Function( ChoiceList list)?  checks,TResult Function( List<MatrixRow> rows,  List<Choice> columns,  bool many)?  matrix,TResult Function( List<FormField> fields,  bool open)?  section,TResult Function()?  button,TResult Function()?  unknown,required TResult orElse(),}) {final _that = this;
switch (_that) {
case FieldKind_Text() when text != null:
return text(_that.start,_that.input,_that.long);case FieldKind_Check() when check != null:
return check(_that.start);case FieldKind_Radio() when radio != null:
return radio(_that.list);case FieldKind_Menu() when menu != null:
return menu(_that.list,_that.many);case FieldKind_Day() when day != null:
return day(_that.withTime,_that.start,_that.first,_that.last,_that.step,_that.zone);case FieldKind_Checks() when checks != null:
return checks(_that.list);case FieldKind_Matrix() when matrix != null:
return matrix(_that.rows,_that.columns,_that.many);case FieldKind_Section() when section != null:
return section(_that.fields,_that.open);case FieldKind_Button() when button != null:
return button();case FieldKind_Unknown() when unknown != null:
return unknown();case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String start,  TextInput input,  bool long)  text,required TResult Function( bool start)  check,required TResult Function( ChoiceList list)  radio,required TResult Function( ChoiceList list,  bool many)  menu,required TResult Function( bool withTime,  String start,  String first,  String last,  int step,  String zone)  day,required TResult Function( ChoiceList list)  checks,required TResult Function( List<MatrixRow> rows,  List<Choice> columns,  bool many)  matrix,required TResult Function( List<FormField> fields,  bool open)  section,required TResult Function()  button,required TResult Function()  unknown,}) {final _that = this;
switch (_that) {
case FieldKind_Text():
return text(_that.start,_that.input,_that.long);case FieldKind_Check():
return check(_that.start);case FieldKind_Radio():
return radio(_that.list);case FieldKind_Menu():
return menu(_that.list,_that.many);case FieldKind_Day():
return day(_that.withTime,_that.start,_that.first,_that.last,_that.step,_that.zone);case FieldKind_Checks():
return checks(_that.list);case FieldKind_Matrix():
return matrix(_that.rows,_that.columns,_that.many);case FieldKind_Section():
return section(_that.fields,_that.open);case FieldKind_Button():
return button();case FieldKind_Unknown():
return unknown();}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String start,  TextInput input,  bool long)?  text,TResult? Function( bool start)?  check,TResult? Function( ChoiceList list)?  radio,TResult? Function( ChoiceList list,  bool many)?  menu,TResult? Function( bool withTime,  String start,  String first,  String last,  int step,  String zone)?  day,TResult? Function( ChoiceList list)?  checks,TResult? Function( List<MatrixRow> rows,  List<Choice> columns,  bool many)?  matrix,TResult? Function( List<FormField> fields,  bool open)?  section,TResult? Function()?  button,TResult? Function()?  unknown,}) {final _that = this;
switch (_that) {
case FieldKind_Text() when text != null:
return text(_that.start,_that.input,_that.long);case FieldKind_Check() when check != null:
return check(_that.start);case FieldKind_Radio() when radio != null:
return radio(_that.list);case FieldKind_Menu() when menu != null:
return menu(_that.list,_that.many);case FieldKind_Day() when day != null:
return day(_that.withTime,_that.start,_that.first,_that.last,_that.step,_that.zone);case FieldKind_Checks() when checks != null:
return checks(_that.list);case FieldKind_Matrix() when matrix != null:
return matrix(_that.rows,_that.columns,_that.many);case FieldKind_Section() when section != null:
return section(_that.fields,_that.open);case FieldKind_Button() when button != null:
return button();case FieldKind_Unknown() when unknown != null:
return unknown();case _:
  return null;

}
}

}

/// @nodoc


class FieldKind_Text extends FieldKind {
  const FieldKind_Text({required this.start, required this.input, required this.long}): super._();
  

/// What it starts with.
 final  String start;
/// What is typed there.
 final  TextInput input;
/// More than one line fits.
 final  bool long;

/// Create a copy of FieldKind
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$FieldKind_TextCopyWith<FieldKind_Text> get copyWith => _$FieldKind_TextCopyWithImpl<FieldKind_Text>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is FieldKind_Text&&(identical(other.start, start) || other.start == start)&&(identical(other.input, input) || other.input == input)&&(identical(other.long, long) || other.long == long));
}


@override
int get hashCode {
    return Object.hash(runtimeType,start,input,long);
}

@override
String toString() {
    return 'FieldKind.text(start: $start, input: $input, long: $long)';
}


}

/// @nodoc
abstract mixin class $FieldKind_TextCopyWith<$Res> implements $FieldKindCopyWith<$Res> {
  factory $FieldKind_TextCopyWith(FieldKind_Text value, $Res Function(FieldKind_Text) _then) = _$FieldKind_TextCopyWithImpl;
@useResult
$Res call({
 String start, TextInput input, bool long
});




}
/// @nodoc
class _$FieldKind_TextCopyWithImpl<$Res>
    implements $FieldKind_TextCopyWith<$Res> {
  _$FieldKind_TextCopyWithImpl(this._self, this._then);

  final FieldKind_Text _self;
  final $Res Function(FieldKind_Text) _then;

/// Create a copy of FieldKind
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? start = null,Object? input = null,Object? long = null,}) {
  return _then(FieldKind_Text(
start: null == start ? _self.start : start // ignore: cast_nullable_to_non_nullable
as String,input: null == input ? _self.input : input // ignore: cast_nullable_to_non_nullable
as TextInput,long: null == long ? _self.long : long // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class FieldKind_Check extends FieldKind {
  const FieldKind_Check({required this.start}): super._();
  

/// It starts checked.
 final  bool start;

/// Create a copy of FieldKind
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$FieldKind_CheckCopyWith<FieldKind_Check> get copyWith => _$FieldKind_CheckCopyWithImpl<FieldKind_Check>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is FieldKind_Check&&(identical(other.start, start) || other.start == start));
}


@override
int get hashCode {
    return Object.hash(runtimeType,start);
}

@override
String toString() {
    return 'FieldKind.check(start: $start)';
}


}

/// @nodoc
abstract mixin class $FieldKind_CheckCopyWith<$Res> implements $FieldKindCopyWith<$Res> {
  factory $FieldKind_CheckCopyWith(FieldKind_Check value, $Res Function(FieldKind_Check) _then) = _$FieldKind_CheckCopyWithImpl;
@useResult
$Res call({
 bool start
});




}
/// @nodoc
class _$FieldKind_CheckCopyWithImpl<$Res>
    implements $FieldKind_CheckCopyWith<$Res> {
  _$FieldKind_CheckCopyWithImpl(this._self, this._then);

  final FieldKind_Check _self;
  final $Res Function(FieldKind_Check) _then;

/// Create a copy of FieldKind
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? start = null,}) {
  return _then(FieldKind_Check(
start: null == start ? _self.start : start // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class FieldKind_Radio extends FieldKind {
  const FieldKind_Radio({required this.list}): super._();
  

/// The choices.
 final  ChoiceList list;

/// Create a copy of FieldKind
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$FieldKind_RadioCopyWith<FieldKind_Radio> get copyWith => _$FieldKind_RadioCopyWithImpl<FieldKind_Radio>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is FieldKind_Radio&&(identical(other.list, list) || other.list == list));
}


@override
int get hashCode {
    return Object.hash(runtimeType,list);
}

@override
String toString() {
    return 'FieldKind.radio(list: $list)';
}


}

/// @nodoc
abstract mixin class $FieldKind_RadioCopyWith<$Res> implements $FieldKindCopyWith<$Res> {
  factory $FieldKind_RadioCopyWith(FieldKind_Radio value, $Res Function(FieldKind_Radio) _then) = _$FieldKind_RadioCopyWithImpl;
@useResult
$Res call({
 ChoiceList list
});




}
/// @nodoc
class _$FieldKind_RadioCopyWithImpl<$Res>
    implements $FieldKind_RadioCopyWith<$Res> {
  _$FieldKind_RadioCopyWithImpl(this._self, this._then);

  final FieldKind_Radio _self;
  final $Res Function(FieldKind_Radio) _then;

/// Create a copy of FieldKind
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? list = null,}) {
  return _then(FieldKind_Radio(
list: null == list ? _self.list : list // ignore: cast_nullable_to_non_nullable
as ChoiceList,
  ));
}


}

/// @nodoc


class FieldKind_Menu extends FieldKind {
  const FieldKind_Menu({required this.list, required this.many}): super._();
  

/// Its choices.
 final  ChoiceList list;
/// More than one can be chosen.
 final  bool many;

/// Create a copy of FieldKind
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$FieldKind_MenuCopyWith<FieldKind_Menu> get copyWith => _$FieldKind_MenuCopyWithImpl<FieldKind_Menu>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is FieldKind_Menu&&(identical(other.list, list) || other.list == list)&&(identical(other.many, many) || other.many == many));
}


@override
int get hashCode {
    return Object.hash(runtimeType,list,many);
}

@override
String toString() {
    return 'FieldKind.menu(list: $list, many: $many)';
}


}

/// @nodoc
abstract mixin class $FieldKind_MenuCopyWith<$Res> implements $FieldKindCopyWith<$Res> {
  factory $FieldKind_MenuCopyWith(FieldKind_Menu value, $Res Function(FieldKind_Menu) _then) = _$FieldKind_MenuCopyWithImpl;
@useResult
$Res call({
 ChoiceList list, bool many
});




}
/// @nodoc
class _$FieldKind_MenuCopyWithImpl<$Res>
    implements $FieldKind_MenuCopyWith<$Res> {
  _$FieldKind_MenuCopyWithImpl(this._self, this._then);

  final FieldKind_Menu _self;
  final $Res Function(FieldKind_Menu) _then;

/// Create a copy of FieldKind
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? list = null,Object? many = null,}) {
  return _then(FieldKind_Menu(
list: null == list ? _self.list : list // ignore: cast_nullable_to_non_nullable
as ChoiceList,many: null == many ? _self.many : many // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class FieldKind_Day extends FieldKind {
  const FieldKind_Day({required this.withTime, required this.start, required this.first, required this.last, required this.step, required this.zone}): super._();
  

/// The time of the day too.
 final  bool withTime;
/// The day it starts with, which `day_from` reads.
 final  String start;
/// The first day it takes, or empty.
 final  String first;
/// The last day it takes, or empty.
 final  String last;
/// The minutes between the times it takes, counted from midnight.
 final  int step;
/// The time zone its time is in, or empty for the user's own.
 final  String zone;

/// Create a copy of FieldKind
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$FieldKind_DayCopyWith<FieldKind_Day> get copyWith => _$FieldKind_DayCopyWithImpl<FieldKind_Day>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is FieldKind_Day&&(identical(other.withTime, withTime) || other.withTime == withTime)&&(identical(other.start, start) || other.start == start)&&(identical(other.first, first) || other.first == first)&&(identical(other.last, last) || other.last == last)&&(identical(other.step, step) || other.step == step)&&(identical(other.zone, zone) || other.zone == zone));
}


@override
int get hashCode {
    return Object.hash(runtimeType,withTime,start,first,last,step,zone);
}

@override
String toString() {
    return 'FieldKind.day(withTime: $withTime, start: $start, first: $first, last: $last, step: $step, zone: $zone)';
}


}

/// @nodoc
abstract mixin class $FieldKind_DayCopyWith<$Res> implements $FieldKindCopyWith<$Res> {
  factory $FieldKind_DayCopyWith(FieldKind_Day value, $Res Function(FieldKind_Day) _then) = _$FieldKind_DayCopyWithImpl;
@useResult
$Res call({
 bool withTime, String start, String first, String last, int step, String zone
});




}
/// @nodoc
class _$FieldKind_DayCopyWithImpl<$Res>
    implements $FieldKind_DayCopyWith<$Res> {
  _$FieldKind_DayCopyWithImpl(this._self, this._then);

  final FieldKind_Day _self;
  final $Res Function(FieldKind_Day) _then;

/// Create a copy of FieldKind
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? withTime = null,Object? start = null,Object? first = null,Object? last = null,Object? step = null,Object? zone = null,}) {
  return _then(FieldKind_Day(
withTime: null == withTime ? _self.withTime : withTime // ignore: cast_nullable_to_non_nullable
as bool,start: null == start ? _self.start : start // ignore: cast_nullable_to_non_nullable
as String,first: null == first ? _self.first : first // ignore: cast_nullable_to_non_nullable
as String,last: null == last ? _self.last : last // ignore: cast_nullable_to_non_nullable
as String,step: null == step ? _self.step : step // ignore: cast_nullable_to_non_nullable
as int,zone: null == zone ? _self.zone : zone // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class FieldKind_Checks extends FieldKind {
  const FieldKind_Checks({required this.list}): super._();
  

/// The choices.
 final  ChoiceList list;

/// Create a copy of FieldKind
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$FieldKind_ChecksCopyWith<FieldKind_Checks> get copyWith => _$FieldKind_ChecksCopyWithImpl<FieldKind_Checks>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is FieldKind_Checks&&(identical(other.list, list) || other.list == list));
}


@override
int get hashCode {
    return Object.hash(runtimeType,list);
}

@override
String toString() {
    return 'FieldKind.checks(list: $list)';
}


}

/// @nodoc
abstract mixin class $FieldKind_ChecksCopyWith<$Res> implements $FieldKindCopyWith<$Res> {
  factory $FieldKind_ChecksCopyWith(FieldKind_Checks value, $Res Function(FieldKind_Checks) _then) = _$FieldKind_ChecksCopyWithImpl;
@useResult
$Res call({
 ChoiceList list
});




}
/// @nodoc
class _$FieldKind_ChecksCopyWithImpl<$Res>
    implements $FieldKind_ChecksCopyWith<$Res> {
  _$FieldKind_ChecksCopyWithImpl(this._self, this._then);

  final FieldKind_Checks _self;
  final $Res Function(FieldKind_Checks) _then;

/// Create a copy of FieldKind
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? list = null,}) {
  return _then(FieldKind_Checks(
list: null == list ? _self.list : list // ignore: cast_nullable_to_non_nullable
as ChoiceList,
  ));
}


}

/// @nodoc


class FieldKind_Matrix extends FieldKind {
  const FieldKind_Matrix({required  List<MatrixRow> rows, required  List<Choice> columns, required this.many}): _rows = rows,_columns = columns,super._();
  

/// The things, each with the values chosen at the start.
 final  List<MatrixRow> _rows;
/// The things, each with the values chosen at the start.
 List<MatrixRow> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}

/// The choices.
 final  List<Choice> _columns;
/// The choices.
 List<Choice> get columns {
  if (_columns is EqualUnmodifiableListView) return _columns;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_columns);
}

/// A row takes more than one.
 final  bool many;

/// Create a copy of FieldKind
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$FieldKind_MatrixCopyWith<FieldKind_Matrix> get copyWith => _$FieldKind_MatrixCopyWithImpl<FieldKind_Matrix>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is FieldKind_Matrix&&const DeepCollectionEquality().equals(other.rows, _rows)&&const DeepCollectionEquality().equals(other.columns, _columns)&&(identical(other.many, many) || other.many == many));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_rows),const DeepCollectionEquality().hash(_columns),many);
}

@override
String toString() {
    return 'FieldKind.matrix(rows: $rows, columns: $columns, many: $many)';
}


}

/// @nodoc
abstract mixin class $FieldKind_MatrixCopyWith<$Res> implements $FieldKindCopyWith<$Res> {
  factory $FieldKind_MatrixCopyWith(FieldKind_Matrix value, $Res Function(FieldKind_Matrix) _then) = _$FieldKind_MatrixCopyWithImpl;
@useResult
$Res call({
 List<MatrixRow> rows, List<Choice> columns, bool many
});




}
/// @nodoc
class _$FieldKind_MatrixCopyWithImpl<$Res>
    implements $FieldKind_MatrixCopyWith<$Res> {
  _$FieldKind_MatrixCopyWithImpl(this._self, this._then);

  final FieldKind_Matrix _self;
  final $Res Function(FieldKind_Matrix) _then;

/// Create a copy of FieldKind
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? rows = null,Object? columns = null,Object? many = null,}) {
  return _then(FieldKind_Matrix(
rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<MatrixRow>,columns: null == columns ? _self._columns : columns // ignore: cast_nullable_to_non_nullable
as List<Choice>,many: null == many ? _self.many : many // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class FieldKind_Section extends FieldKind {
  const FieldKind_Section({required  List<FormField> fields, required this.open}): _fields = fields,super._();
  

/// Its fields.
 final  List<FormField> _fields;
/// Its fields.
 List<FormField> get fields {
  if (_fields is EqualUnmodifiableListView) return _fields;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_fields);
}

/// It starts open.
 final  bool open;

/// Create a copy of FieldKind
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$FieldKind_SectionCopyWith<FieldKind_Section> get copyWith => _$FieldKind_SectionCopyWithImpl<FieldKind_Section>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is FieldKind_Section&&const DeepCollectionEquality().equals(other.fields, _fields)&&(identical(other.open, open) || other.open == open));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_fields),open);
}

@override
String toString() {
    return 'FieldKind.section(fields: $fields, open: $open)';
}


}

/// @nodoc
abstract mixin class $FieldKind_SectionCopyWith<$Res> implements $FieldKindCopyWith<$Res> {
  factory $FieldKind_SectionCopyWith(FieldKind_Section value, $Res Function(FieldKind_Section) _then) = _$FieldKind_SectionCopyWithImpl;
@useResult
$Res call({
 List<FormField> fields, bool open
});




}
/// @nodoc
class _$FieldKind_SectionCopyWithImpl<$Res>
    implements $FieldKind_SectionCopyWith<$Res> {
  _$FieldKind_SectionCopyWithImpl(this._self, this._then);

  final FieldKind_Section _self;
  final $Res Function(FieldKind_Section) _then;

/// Create a copy of FieldKind
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? fields = null,Object? open = null,}) {
  return _then(FieldKind_Section(
fields: null == fields ? _self._fields : fields // ignore: cast_nullable_to_non_nullable
as List<FormField>,open: null == open ? _self.open : open // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class FieldKind_Button extends FieldKind {
  const FieldKind_Button(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is FieldKind_Button);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'FieldKind.button()';
}


}




/// @nodoc


class FieldKind_Unknown extends FieldKind {
  const FieldKind_Unknown(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is FieldKind_Unknown);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'FieldKind.unknown()';
}


}




/// @nodoc
mixin _$FilledValue {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is FilledValue);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'FilledValue()';
}


}

/// @nodoc
class $FilledValueCopyWith<$Res>  {
$FilledValueCopyWith(FilledValue _, $Res Function(FilledValue) __);
}


/// Adds pattern-matching-related methods to [FilledValue].
extension FilledValuePatterns on FilledValue {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( FilledValue_Text value)?  text,TResult Function( FilledValue_Check value)?  check,TResult Function( FilledValue_Chosen value)?  chosen,TResult Function( FilledValue_Day value)?  day,TResult Function( FilledValue_Time value)?  time,TResult Function( FilledValue_Rows value)?  rows,required TResult orElse(),}){
final _that = this;
switch (_that) {
case FilledValue_Text() when text != null:
return text(_that);case FilledValue_Check() when check != null:
return check(_that);case FilledValue_Chosen() when chosen != null:
return chosen(_that);case FilledValue_Day() when day != null:
return day(_that);case FilledValue_Time() when time != null:
return time(_that);case FilledValue_Rows() when rows != null:
return rows(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( FilledValue_Text value)  text,required TResult Function( FilledValue_Check value)  check,required TResult Function( FilledValue_Chosen value)  chosen,required TResult Function( FilledValue_Day value)  day,required TResult Function( FilledValue_Time value)  time,required TResult Function( FilledValue_Rows value)  rows,}){
final _that = this;
switch (_that) {
case FilledValue_Text():
return text(_that);case FilledValue_Check():
return check(_that);case FilledValue_Chosen():
return chosen(_that);case FilledValue_Day():
return day(_that);case FilledValue_Time():
return time(_that);case FilledValue_Rows():
return rows(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( FilledValue_Text value)?  text,TResult? Function( FilledValue_Check value)?  check,TResult? Function( FilledValue_Chosen value)?  chosen,TResult? Function( FilledValue_Day value)?  day,TResult? Function( FilledValue_Time value)?  time,TResult? Function( FilledValue_Rows value)?  rows,}){
final _that = this;
switch (_that) {
case FilledValue_Text() when text != null:
return text(_that);case FilledValue_Check() when check != null:
return check(_that);case FilledValue_Chosen() when chosen != null:
return chosen(_that);case FilledValue_Day() when day != null:
return day(_that);case FilledValue_Time() when time != null:
return time(_that);case FilledValue_Rows() when rows != null:
return rows(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String text)?  text,TResult Function( bool checked)?  check,TResult Function( List<Choice> choices)?  chosen,TResult Function( Day? day)?  day,TResult Function( PlatformInt64? at)?  time,TResult Function( List<List<String>> rows)?  rows,required TResult orElse(),}) {final _that = this;
switch (_that) {
case FilledValue_Text() when text != null:
return text(_that.text);case FilledValue_Check() when check != null:
return check(_that.checked);case FilledValue_Chosen() when chosen != null:
return chosen(_that.choices);case FilledValue_Day() when day != null:
return day(_that.day);case FilledValue_Time() when time != null:
return time(_that.at);case FilledValue_Rows() when rows != null:
return rows(_that.rows);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String text)  text,required TResult Function( bool checked)  check,required TResult Function( List<Choice> choices)  chosen,required TResult Function( Day? day)  day,required TResult Function( PlatformInt64? at)  time,required TResult Function( List<List<String>> rows)  rows,}) {final _that = this;
switch (_that) {
case FilledValue_Text():
return text(_that.text);case FilledValue_Check():
return check(_that.checked);case FilledValue_Chosen():
return chosen(_that.choices);case FilledValue_Day():
return day(_that.day);case FilledValue_Time():
return time(_that.at);case FilledValue_Rows():
return rows(_that.rows);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String text)?  text,TResult? Function( bool checked)?  check,TResult? Function( List<Choice> choices)?  chosen,TResult? Function( Day? day)?  day,TResult? Function( PlatformInt64? at)?  time,TResult? Function( List<List<String>> rows)?  rows,}) {final _that = this;
switch (_that) {
case FilledValue_Text() when text != null:
return text(_that.text);case FilledValue_Check() when check != null:
return check(_that.checked);case FilledValue_Chosen() when chosen != null:
return chosen(_that.choices);case FilledValue_Day() when day != null:
return day(_that.day);case FilledValue_Time() when time != null:
return time(_that.at);case FilledValue_Rows() when rows != null:
return rows(_that.rows);case _:
  return null;

}
}

}

/// @nodoc


class FilledValue_Text extends FilledValue {
  const FilledValue_Text({required this.text}): super._();
  

/// The text.
 final  String text;

/// Create a copy of FilledValue
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$FilledValue_TextCopyWith<FilledValue_Text> get copyWith => _$FilledValue_TextCopyWithImpl<FilledValue_Text>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is FilledValue_Text&&(identical(other.text, text) || other.text == text));
}


@override
int get hashCode {
    return Object.hash(runtimeType,text);
}

@override
String toString() {
    return 'FilledValue.text(text: $text)';
}


}

/// @nodoc
abstract mixin class $FilledValue_TextCopyWith<$Res> implements $FilledValueCopyWith<$Res> {
  factory $FilledValue_TextCopyWith(FilledValue_Text value, $Res Function(FilledValue_Text) _then) = _$FilledValue_TextCopyWithImpl;
@useResult
$Res call({
 String text
});




}
/// @nodoc
class _$FilledValue_TextCopyWithImpl<$Res>
    implements $FilledValue_TextCopyWith<$Res> {
  _$FilledValue_TextCopyWithImpl(this._self, this._then);

  final FilledValue_Text _self;
  final $Res Function(FilledValue_Text) _then;

/// Create a copy of FilledValue
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? text = null,}) {
  return _then(FilledValue_Text(
text: null == text ? _self.text : text // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class FilledValue_Check extends FilledValue {
  const FilledValue_Check({required this.checked}): super._();
  

/// It is checked.
 final  bool checked;

/// Create a copy of FilledValue
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$FilledValue_CheckCopyWith<FilledValue_Check> get copyWith => _$FilledValue_CheckCopyWithImpl<FilledValue_Check>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is FilledValue_Check&&(identical(other.checked, checked) || other.checked == checked));
}


@override
int get hashCode {
    return Object.hash(runtimeType,checked);
}

@override
String toString() {
    return 'FilledValue.check(checked: $checked)';
}


}

/// @nodoc
abstract mixin class $FilledValue_CheckCopyWith<$Res> implements $FilledValueCopyWith<$Res> {
  factory $FilledValue_CheckCopyWith(FilledValue_Check value, $Res Function(FilledValue_Check) _then) = _$FilledValue_CheckCopyWithImpl;
@useResult
$Res call({
 bool checked
});




}
/// @nodoc
class _$FilledValue_CheckCopyWithImpl<$Res>
    implements $FilledValue_CheckCopyWith<$Res> {
  _$FilledValue_CheckCopyWithImpl(this._self, this._then);

  final FilledValue_Check _self;
  final $Res Function(FilledValue_Check) _then;

/// Create a copy of FilledValue
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? checked = null,}) {
  return _then(FilledValue_Check(
checked: null == checked ? _self.checked : checked // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class FilledValue_Chosen extends FilledValue {
  const FilledValue_Chosen({required  List<Choice> choices}): _choices = choices,super._();
  

/// The choices, in the order they were made.
 final  List<Choice> _choices;
/// The choices, in the order they were made.
 List<Choice> get choices {
  if (_choices is EqualUnmodifiableListView) return _choices;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_choices);
}


/// Create a copy of FilledValue
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$FilledValue_ChosenCopyWith<FilledValue_Chosen> get copyWith => _$FilledValue_ChosenCopyWithImpl<FilledValue_Chosen>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is FilledValue_Chosen&&const DeepCollectionEquality().equals(other.choices, _choices));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_choices));
}

@override
String toString() {
    return 'FilledValue.chosen(choices: $choices)';
}


}

/// @nodoc
abstract mixin class $FilledValue_ChosenCopyWith<$Res> implements $FilledValueCopyWith<$Res> {
  factory $FilledValue_ChosenCopyWith(FilledValue_Chosen value, $Res Function(FilledValue_Chosen) _then) = _$FilledValue_ChosenCopyWithImpl;
@useResult
$Res call({
 List<Choice> choices
});




}
/// @nodoc
class _$FilledValue_ChosenCopyWithImpl<$Res>
    implements $FilledValue_ChosenCopyWith<$Res> {
  _$FilledValue_ChosenCopyWithImpl(this._self, this._then);

  final FilledValue_Chosen _self;
  final $Res Function(FilledValue_Chosen) _then;

/// Create a copy of FilledValue
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? choices = null,}) {
  return _then(FilledValue_Chosen(
choices: null == choices ? _self._choices : choices // ignore: cast_nullable_to_non_nullable
as List<Choice>,
  ));
}


}

/// @nodoc


class FilledValue_Day extends FilledValue {
  const FilledValue_Day({this.day}): super._();
  

/// The day, or null for none.
 final  Day? day;

/// Create a copy of FilledValue
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$FilledValue_DayCopyWith<FilledValue_Day> get copyWith => _$FilledValue_DayCopyWithImpl<FilledValue_Day>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is FilledValue_Day&&(identical(other.day, day) || other.day == day));
}


@override
int get hashCode {
    return Object.hash(runtimeType,day);
}

@override
String toString() {
    return 'FilledValue.day(day: $day)';
}


}

/// @nodoc
abstract mixin class $FilledValue_DayCopyWith<$Res> implements $FilledValueCopyWith<$Res> {
  factory $FilledValue_DayCopyWith(FilledValue_Day value, $Res Function(FilledValue_Day) _then) = _$FilledValue_DayCopyWithImpl;
@useResult
$Res call({
 Day? day
});




}
/// @nodoc
class _$FilledValue_DayCopyWithImpl<$Res>
    implements $FilledValue_DayCopyWith<$Res> {
  _$FilledValue_DayCopyWithImpl(this._self, this._then);

  final FilledValue_Day _self;
  final $Res Function(FilledValue_Day) _then;

/// Create a copy of FilledValue
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? day = freezed,}) {
  return _then(FilledValue_Day(
day: freezed == day ? _self.day : day // ignore: cast_nullable_to_non_nullable
as Day?,
  ));
}


}

/// @nodoc


class FilledValue_Time extends FilledValue {
  const FilledValue_Time({this.at}): super._();
  

/// In milliseconds since 1970, or null for none.
 final  PlatformInt64? at;

/// Create a copy of FilledValue
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$FilledValue_TimeCopyWith<FilledValue_Time> get copyWith => _$FilledValue_TimeCopyWithImpl<FilledValue_Time>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is FilledValue_Time&&(identical(other.at, at) || other.at == at));
}


@override
int get hashCode {
    return Object.hash(runtimeType,at);
}

@override
String toString() {
    return 'FilledValue.time(at: $at)';
}


}

/// @nodoc
abstract mixin class $FilledValue_TimeCopyWith<$Res> implements $FilledValueCopyWith<$Res> {
  factory $FilledValue_TimeCopyWith(FilledValue_Time value, $Res Function(FilledValue_Time) _then) = _$FilledValue_TimeCopyWithImpl;
@useResult
$Res call({
 PlatformInt64? at
});




}
/// @nodoc
class _$FilledValue_TimeCopyWithImpl<$Res>
    implements $FilledValue_TimeCopyWith<$Res> {
  _$FilledValue_TimeCopyWithImpl(this._self, this._then);

  final FilledValue_Time _self;
  final $Res Function(FilledValue_Time) _then;

/// Create a copy of FilledValue
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? at = freezed,}) {
  return _then(FilledValue_Time(
at: freezed == at ? _self.at : at // ignore: cast_nullable_to_non_nullable
as PlatformInt64?,
  ));
}


}

/// @nodoc


class FilledValue_Rows extends FilledValue {
  const FilledValue_Rows({required  List<List<String>> rows}): _rows = rows,super._();
  

/// The values, in the order of the rows.
 final  List<List<String>> _rows;
/// The values, in the order of the rows.
 List<List<String>> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}


/// Create a copy of FilledValue
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$FilledValue_RowsCopyWith<FilledValue_Rows> get copyWith => _$FilledValue_RowsCopyWithImpl<FilledValue_Rows>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is FilledValue_Rows&&const DeepCollectionEquality().equals(other.rows, _rows));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_rows));
}

@override
String toString() {
    return 'FilledValue.rows(rows: $rows)';
}


}

/// @nodoc
abstract mixin class $FilledValue_RowsCopyWith<$Res> implements $FilledValueCopyWith<$Res> {
  factory $FilledValue_RowsCopyWith(FilledValue_Rows value, $Res Function(FilledValue_Rows) _then) = _$FilledValue_RowsCopyWithImpl;
@useResult
$Res call({
 List<List<String>> rows
});




}
/// @nodoc
class _$FilledValue_RowsCopyWithImpl<$Res>
    implements $FilledValue_RowsCopyWith<$Res> {
  _$FilledValue_RowsCopyWithImpl(this._self, this._then);

  final FilledValue_Rows _self;
  final $Res Function(FilledValue_Rows) _then;

/// Create a copy of FilledValue
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? rows = null,}) {
  return _then(FilledValue_Rows(
rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<List<String>>,
  ));
}


}

// dart format on
