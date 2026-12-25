package main

import (
	"bytes"
	"context"
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/sha256"
	"crypto/x509"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"os"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"time"
)

const (
	appleService = "https://api.push.apple.com"
	appleSandbox = "https://api.sandbox.push.apple.com"
	// Apple wants a new pass within the hour, and not more than every 20
	// minutes.
	passLasts = 45 * time.Minute
	// How long Apple keeps a notification for a phone that is off.
	keptFor = 3 * 24 * time.Hour
)

// errGone is Apple's answer for an app that is no longer on the phone.
var errGone = errors.New("the app is not on that phone")

// apple sends notifications through Apple's service.
type apple struct {
	client           *http.Client
	key              *ecdsa.PrivateKey
	keyID, team, app string
	service, sandbox string
	// Between tries.
	pause time.Duration
	// Whether a phone took a notification, so the app ID is right.
	works atomic.Bool

	mu     sync.Mutex
	pass   string
	passed time.Time
}

func newApple(s settings) (*apple, error) {
	trim := strings.TrimSpace
	a := &apple{
		keyID:   trim(s.AppleKeyID),
		team:    trim(s.AppleTeamID),
		app:     trim(s.AppID),
		service: appleService,
		sandbox: appleSandbox,
		pause:   time.Second,
	}
	if trim(s.AppleKey) == "" || a.keyID == "" || a.team == "" || a.app == "" {
		return nil, errors.New("the Apple key, its ID, the team ID or the app ID is missing in the plugin's settings")
	}
	key, err := readKey(s.AppleKey)
	if err != nil {
		return nil, err
	}
	a.key = key
	// For the tests, which run a server of their own in place of Apple's.
	if url := os.Getenv("MATTY_APNS_URL"); url != "" {
		a.service, a.sandbox = url, url
	}
	a.client = &http.Client{
		Timeout: 20 * time.Second,
		Transport: &http.Transport{
			Proxy:               http.ProxyFromEnvironment,
			ForceAttemptHTTP2:   true,
			TLSHandshakeTimeout: 10 * time.Second,
			IdleConnTimeout:     30 * time.Minute,
			// Finds out when a connection has died quietly.
			HTTP2: &http.HTTP2Config{SendPingTimeout: time.Minute, PingTimeout: 10 * time.Second},
		},
		CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse },
	}
	return a, nil
}

// readKey reads a .p8 file, also one that lost its line breaks.
func readKey(text string) (*ecdsa.PrivateKey, error) {
	bad := errors.New("the Apple key is not what is in a .p8 file from Apple")
	text = strings.ReplaceAll(text, "-----BEGIN PRIVATE KEY-----", "")
	text = strings.ReplaceAll(text, "-----END PRIVATE KEY-----", "")
	// A person can paste the two characters \n for a line break.
	text = strings.ReplaceAll(text, `\n`, "")
	der, err := base64.StdEncoding.DecodeString(strings.Join(strings.Fields(text), ""))
	if err != nil {
		return nil, bad
	}
	parsed, err := x509.ParsePKCS8PrivateKey(der)
	if err != nil {
		return nil, bad
	}
	key, ok := parsed.(*ecdsa.PrivateKey)
	if !ok || key.Curve != elliptic.P256() {
		return nil, bad
	}
	return key, nil
}

// authorization is the pass that says who is sending. It is another one than
// old, which Apple did not take.
func (a *apple) authorization(old string) (string, error) {
	a.mu.Lock()
	defer a.mu.Unlock()
	if a.pass != "" && a.pass != old && time.Since(a.passed) < passLasts {
		return a.pass, nil
	}
	now := time.Now()
	part := base64.RawURLEncoding.EncodeToString
	header, err := json.Marshal(map[string]any{"alg": "ES256", "kid": a.keyID})
	if err != nil {
		return "", err
	}
	claims, err := json.Marshal(map[string]any{"iss": a.team, "iat": now.Unix()})
	if err != nil {
		return "", err
	}
	text := part(header) + "." + part(claims)
	sum := sha256.Sum256([]byte(text))
	r, s, err := ecdsa.Sign(rand.Reader, a.key, sum[:])
	if err != nil {
		return "", err
	}
	signature := make([]byte, 64)
	r.FillBytes(signature[:32])
	s.FillBytes(signature[32:])
	a.pass, a.passed = "bearer "+text+"."+part(signature), now
	return a.pass, nil
}

// refusal is Apple saying no.
type refusal struct {
	status int
	reason string
}

func (r refusal) Error() string {
	return fmt.Sprintf("Apple answered %d %s", r.status, r.reason)
}

// post sends once, and answers with the pass it used.
func (a *apple) post(ctx context.Context, n notification, body []byte, old string) (string, error) {
	pass, err := a.authorization(old)
	if err != nil {
		return "", err
	}
	service := a.service
	if n.sandbox {
		service = a.sandbox
	}
	request, err := http.NewRequestWithContext(ctx, http.MethodPost, service+"/3/device/"+n.token, bytes.NewReader(body))
	if err != nil {
		return pass, err
	}
	priority := "5"
	if n.urgent {
		priority = "10"
	}
	for name, value := range map[string]string{
		"authorization":    pass,
		"apns-topic":       a.app,
		"apns-push-type":   "alert",
		"apns-priority":    priority,
		"apns-expiration":  strconv.FormatInt(time.Now().Add(keptFor).Unix(), 10),
		"apns-collapse-id": n.id,
		"content-type":     "application/json",
	} {
		if value != "" {
			request.Header.Set(name, value)
		}
	}
	response, err := a.client.Do(request)
	if err != nil {
		// Its text has the address, which has the phone's token.
		return pass, errors.New(strings.ReplaceAll(err.Error(), n.token, "…"))
	}
	defer response.Body.Close()
	answer, _ := io.ReadAll(io.LimitReader(response.Body, 4096))
	if response.StatusCode == http.StatusOK {
		return pass, nil
	}
	var said struct{ Reason string }
	_ = json.Unmarshal(answer, &said)
	return pass, refusal{response.StatusCode, said.Reason}
}

// send sends a notification, more than once when Apple is busy or out of reach.
func (a *apple) send(ctx context.Context, n notification) error {
	body, err := json.Marshal(n.body)
	if err != nil {
		return err
	}
	var pass, old string
	renewed := false
	for try := 0; ; try++ {
		pass, err = a.post(ctx, n, body, old)
		if err == nil {
			a.works.Store(true)
			return nil
		}
		if no, ok := errors.AsType[refusal](err); ok {
			switch {
			case no.status == http.StatusGone, no.reason == "BadDeviceToken",
				// Or the app ID in the settings is wrong, and then every
				// phone gets this.
				no.reason == "DeviceTokenNotForTopic" && a.works.Load():
				return errGone
			case no.reason == "ExpiredProviderToken" && !renewed:
				// The server's clock was wrong, or it slept.
				renewed, old = true, pass
				continue
			case no.status != http.StatusTooManyRequests && no.status < 500:
				return err
			}
		}
		if try >= 3 {
			return err
		}
		select {
		case <-ctx.Done():
			return ctx.Err()
		case <-time.After(a.pause << try):
		}
	}
}

// try asks Apple about a phone that does not exist. Apple only says so to
// someone with a good key.
func (a *apple) try(ctx context.Context) error {
	nobody := notification{
		token: strings.Repeat("0", 64),
		body:  map[string]any{"aps": map[string]any{"content-available": 1}},
	}
	first := a.send(ctx, nobody)
	if first == nil || first == errGone {
		return nil
	}
	// A key can be for the test service only.
	nobody.sandbox = true
	if err := a.send(ctx, nobody); err == nil || err == errGone {
		return nil
	}
	if no, ok := errors.AsType[refusal](first); ok {
		switch no.reason {
		case "InvalidProviderToken", "MissingProviderToken", "ExpiredProviderToken":
			return fmt.Errorf("Apple does not accept the key with this key ID and team ID (%s)", no.reason)
		case "TopicDisallowed", "BadTopic", "MissingTopic":
			return fmt.Errorf("Apple does not accept the app ID %s with this key (%s)", a.app, no.reason)
		}
		return first
	}
	return fmt.Errorf("cannot reach Apple's service: %w", first)
}
