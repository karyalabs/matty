// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint, type=warning, deprecated_member_use, deprecated_member_use_from_same_package
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'commands.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$SendStep {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SendStep);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'SendStep()';
}


}

/// @nodoc
class $SendStepCopyWith<$Res>  {
$SendStepCopyWith(SendStep _, $Res Function(SendStep) __);
}


/// Adds pattern-matching-related methods to [SendStep].
extension SendStepPatterns on SendStep {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( SendStep_Message value)?  message,TResult Function( SendStep_Wait value)?  wait,TResult Function( SendStep_Done value)?  done,TResult Function( SendStep_Search value)?  search,TResult Function( SendStep_Settings value)?  settings,TResult Function( SendStep_SignOut value)?  signOut,TResult Function( SendStep_Leave value)?  leave,TResult Function( SendStep_EditChannel value)?  editChannel,required TResult orElse(),}){
final _that = this;
switch (_that) {
case SendStep_Message() when message != null:
return message(_that);case SendStep_Wait() when wait != null:
return wait(_that);case SendStep_Done() when done != null:
return done(_that);case SendStep_Search() when search != null:
return search(_that);case SendStep_Settings() when settings != null:
return settings(_that);case SendStep_SignOut() when signOut != null:
return signOut(_that);case SendStep_Leave() when leave != null:
return leave(_that);case SendStep_EditChannel() when editChannel != null:
return editChannel(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( SendStep_Message value)  message,required TResult Function( SendStep_Wait value)  wait,required TResult Function( SendStep_Done value)  done,required TResult Function( SendStep_Search value)  search,required TResult Function( SendStep_Settings value)  settings,required TResult Function( SendStep_SignOut value)  signOut,required TResult Function( SendStep_Leave value)  leave,required TResult Function( SendStep_EditChannel value)  editChannel,}){
final _that = this;
switch (_that) {
case SendStep_Message():
return message(_that);case SendStep_Wait():
return wait(_that);case SendStep_Done():
return done(_that);case SendStep_Search():
return search(_that);case SendStep_Settings():
return settings(_that);case SendStep_SignOut():
return signOut(_that);case SendStep_Leave():
return leave(_that);case SendStep_EditChannel():
return editChannel(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( SendStep_Message value)?  message,TResult? Function( SendStep_Wait value)?  wait,TResult? Function( SendStep_Done value)?  done,TResult? Function( SendStep_Search value)?  search,TResult? Function( SendStep_Settings value)?  settings,TResult? Function( SendStep_SignOut value)?  signOut,TResult? Function( SendStep_Leave value)?  leave,TResult? Function( SendStep_EditChannel value)?  editChannel,}){
final _that = this;
switch (_that) {
case SendStep_Message() when message != null:
return message(_that);case SendStep_Wait() when wait != null:
return wait(_that);case SendStep_Done() when done != null:
return done(_that);case SendStep_Search() when search != null:
return search(_that);case SendStep_Settings() when settings != null:
return settings(_that);case SendStep_SignOut() when signOut != null:
return signOut(_that);case SendStep_Leave() when leave != null:
return leave(_that);case SendStep_EditChannel() when editChannel != null:
return editChannel(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String text)?  message,TResult Function()?  wait,TResult Function( String said)?  done,TResult Function( String terms)?  search,TResult Function()?  settings,TResult Function()?  signOut,TResult Function()?  leave,TResult Function()?  editChannel,required TResult orElse(),}) {final _that = this;
switch (_that) {
case SendStep_Message() when message != null:
return message(_that.text);case SendStep_Wait() when wait != null:
return wait();case SendStep_Done() when done != null:
return done(_that.said);case SendStep_Search() when search != null:
return search(_that.terms);case SendStep_Settings() when settings != null:
return settings();case SendStep_SignOut() when signOut != null:
return signOut();case SendStep_Leave() when leave != null:
return leave();case SendStep_EditChannel() when editChannel != null:
return editChannel();case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String text)  message,required TResult Function()  wait,required TResult Function( String said)  done,required TResult Function( String terms)  search,required TResult Function()  settings,required TResult Function()  signOut,required TResult Function()  leave,required TResult Function()  editChannel,}) {final _that = this;
switch (_that) {
case SendStep_Message():
return message(_that.text);case SendStep_Wait():
return wait();case SendStep_Done():
return done(_that.said);case SendStep_Search():
return search(_that.terms);case SendStep_Settings():
return settings();case SendStep_SignOut():
return signOut();case SendStep_Leave():
return leave();case SendStep_EditChannel():
return editChannel();}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String text)?  message,TResult? Function()?  wait,TResult? Function( String said)?  done,TResult? Function( String terms)?  search,TResult? Function()?  settings,TResult? Function()?  signOut,TResult? Function()?  leave,TResult? Function()?  editChannel,}) {final _that = this;
switch (_that) {
case SendStep_Message() when message != null:
return message(_that.text);case SendStep_Wait() when wait != null:
return wait();case SendStep_Done() when done != null:
return done(_that.said);case SendStep_Search() when search != null:
return search(_that.terms);case SendStep_Settings() when settings != null:
return settings();case SendStep_SignOut() when signOut != null:
return signOut();case SendStep_Leave() when leave != null:
return leave();case SendStep_EditChannel() when editChannel != null:
return editChannel();case _:
  return null;

}
}

}

/// @nodoc


class SendStep_Message extends SendStep {
  const SendStep_Message({required this.text}): super._();
  

/// Its text.
 final  String text;

/// Create a copy of SendStep
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$SendStep_MessageCopyWith<SendStep_Message> get copyWith => _$SendStep_MessageCopyWithImpl<SendStep_Message>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SendStep_Message&&(identical(other.text, text) || other.text == text));
}


@override
int get hashCode {
    return Object.hash(runtimeType,text);
}

@override
String toString() {
    return 'SendStep.message(text: $text)';
}


}

/// @nodoc
abstract mixin class $SendStep_MessageCopyWith<$Res> implements $SendStepCopyWith<$Res> {
  factory $SendStep_MessageCopyWith(SendStep_Message value, $Res Function(SendStep_Message) _then) = _$SendStep_MessageCopyWithImpl;
@useResult
$Res call({
 String text
});




}
/// @nodoc
class _$SendStep_MessageCopyWithImpl<$Res>
    implements $SendStep_MessageCopyWith<$Res> {
  _$SendStep_MessageCopyWithImpl(this._self, this._then);

  final SendStep_Message _self;
  final $Res Function(SendStep_Message) _then;

/// Create a copy of SendStep
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? text = null,}) {
  return _then(SendStep_Message(
text: null == text ? _self.text : text // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class SendStep_Wait extends SendStep {
  const SendStep_Wait(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SendStep_Wait);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'SendStep.wait()';
}


}




/// @nodoc


class SendStep_Done extends SendStep {
  const SendStep_Done({required this.said}): super._();
  

/// What was done.
 final  String said;

/// Create a copy of SendStep
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$SendStep_DoneCopyWith<SendStep_Done> get copyWith => _$SendStep_DoneCopyWithImpl<SendStep_Done>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SendStep_Done&&(identical(other.said, said) || other.said == said));
}


@override
int get hashCode {
    return Object.hash(runtimeType,said);
}

@override
String toString() {
    return 'SendStep.done(said: $said)';
}


}

/// @nodoc
abstract mixin class $SendStep_DoneCopyWith<$Res> implements $SendStepCopyWith<$Res> {
  factory $SendStep_DoneCopyWith(SendStep_Done value, $Res Function(SendStep_Done) _then) = _$SendStep_DoneCopyWithImpl;
@useResult
$Res call({
 String said
});




}
/// @nodoc
class _$SendStep_DoneCopyWithImpl<$Res>
    implements $SendStep_DoneCopyWith<$Res> {
  _$SendStep_DoneCopyWithImpl(this._self, this._then);

  final SendStep_Done _self;
  final $Res Function(SendStep_Done) _then;

/// Create a copy of SendStep
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? said = null,}) {
  return _then(SendStep_Done(
said: null == said ? _self.said : said // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class SendStep_Search extends SendStep {
  const SendStep_Search({required this.terms}): super._();
  

/// What for, or empty.
 final  String terms;

/// Create a copy of SendStep
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$SendStep_SearchCopyWith<SendStep_Search> get copyWith => _$SendStep_SearchCopyWithImpl<SendStep_Search>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SendStep_Search&&(identical(other.terms, terms) || other.terms == terms));
}


@override
int get hashCode {
    return Object.hash(runtimeType,terms);
}

@override
String toString() {
    return 'SendStep.search(terms: $terms)';
}


}

/// @nodoc
abstract mixin class $SendStep_SearchCopyWith<$Res> implements $SendStepCopyWith<$Res> {
  factory $SendStep_SearchCopyWith(SendStep_Search value, $Res Function(SendStep_Search) _then) = _$SendStep_SearchCopyWithImpl;
@useResult
$Res call({
 String terms
});




}
/// @nodoc
class _$SendStep_SearchCopyWithImpl<$Res>
    implements $SendStep_SearchCopyWith<$Res> {
  _$SendStep_SearchCopyWithImpl(this._self, this._then);

  final SendStep_Search _self;
  final $Res Function(SendStep_Search) _then;

/// Create a copy of SendStep
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? terms = null,}) {
  return _then(SendStep_Search(
terms: null == terms ? _self.terms : terms // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class SendStep_Settings extends SendStep {
  const SendStep_Settings(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SendStep_Settings);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'SendStep.settings()';
}


}




/// @nodoc


class SendStep_SignOut extends SendStep {
  const SendStep_SignOut(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SendStep_SignOut);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'SendStep.signOut()';
}


}




/// @nodoc


class SendStep_Leave extends SendStep {
  const SendStep_Leave(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SendStep_Leave);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'SendStep.leave()';
}


}




/// @nodoc


class SendStep_EditChannel extends SendStep {
  const SendStep_EditChannel(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SendStep_EditChannel);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'SendStep.editChannel()';
}


}




// dart format on
