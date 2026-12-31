package main

import (
	"crypto/hmac"
	"crypto/rand"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"errors"
	"net/http"
	"strconv"
	"strings"
	"time"

	"github.com/mattermost/mattermost/server/public/model"
)

// A server can send only which message a notification is about through the
// relay, and have the phone fetch the rest from the server itself. The part
// of the app that does so runs while the app is closed and is not signed in:
// it shows a ticket, which the sealed notification brought. A ticket is for
// one message on one phone, and the answer is sealed for that phone as a
// notification is. docs/notifications.md describes it.

const (
	secretKey = "secret"
	// A phone that was off for longer shows "New message".
	ticketLasts = 7 * 24 * time.Hour
)

// secret signs the tickets. Every server of a cluster has the same.
func (p *Plugin) secret() ([]byte, error) {
	p.mu.Lock()
	defer p.mu.Unlock()
	if p.signs != nil {
		return p.signs, nil
	}
	for range 3 {
		stored, err := p.API.KVGet(secretKey)
		if err != nil {
			return nil, err
		}
		if len(stored) == sha256.Size {
			p.signs = stored
			return stored, nil
		}
		made := make([]byte, sha256.Size)
		if _, err := rand.Read(made); err != nil {
			return nil, err
		}
		// Another server may make one at the same time. The first is it.
		if _, err := p.API.KVCompareAndSet(secretKey, stored, made); err != nil {
			return nil, err
		}
	}
	return nil, errors.New("the secret for tickets could not be kept")
}

// name is how a ticket says which of the user's phones it is for, without
// its session.
func (d device) name() string {
	sum := sha256.Sum256([]byte(d.Session))
	return hex.EncodeToString(sum[:8])
}

func signed(secret []byte, said string) string {
	mac := hmac.New(sha256.New, secret)
	mac.Write([]byte(said))
	return base64.RawURLEncoding.EncodeToString(mac.Sum(nil))
}

// ticket lets one phone fetch one message's notification for a while.
func (p *Plugin) ticket(user string, to device, post string) (string, error) {
	secret, err := p.secret()
	if err != nil {
		return "", err
	}
	until := strconv.FormatInt(time.Now().Add(ticketLasts).Unix(), 10)
	said := strings.Join([]string{user, to.name(), post, until}, ".")
	return said + "." + signed(secret, said), nil
}

// fetched answers a phone that shows a ticket with the notification's words,
// sealed for it. Whatever is wrong with a ticket, the answer is the same.
func (p *Plugin) fetched(w http.ResponseWriter, ticket string) {
	// It holds nothing that another may see, and nothing should keep it.
	w.Header().Set("Cache-Control", "no-store")
	data, ok := p.fetch(ticket)
	if !ok {
		answer(w, http.StatusNotFound, map[string]any{"message": "Not found."})
		return
	}
	answer(w, http.StatusOK, map[string]any{"data": data})
}

func (p *Plugin) fetch(ticket string) (string, bool) {
	parts := strings.Split(ticket, ".")
	if len(ticket) > 300 || len(parts) != 5 {
		return "", false
	}
	secret, err := p.secret()
	if err != nil {
		p.API.LogError("Matty could not read its secret", "error", err.Error())
		return "", false
	}
	user, name, post := parts[0], parts[1], parts[2]
	if !hmac.Equal([]byte(signed(secret, strings.Join(parts[:4], "."))), []byte(parts[4])) {
		return "", false
	}
	if until, err := strconv.ParseInt(parts[3], 10, 64); err != nil || time.Now().Unix() > until {
		return "", false
	}
	devices, _, err := p.devices(user)
	if err != nil {
		return "", false
	}
	for _, device := range devices {
		if device.name() != name {
			continue
		}
		// Not for someone who signed out, or who left the channel since.
		if device.Key == "" || !p.isSignedIn(user, device) {
			return "", false
		}
		contents := model.FullNotification
		if config := p.API.GetConfig(); config != nil {
			contents = deref(config.EmailSettings.PushNotificationContents)
		}
		whole, err := note{kind: noteMessage, badge: -1}.whole(p.API, post, contents)
		if err != nil || !p.API.HasPermissionToChannel(user, whole.channel, model.PermissionReadChannel) {
			return "", false
		}
		sealed, err := whole.seal(device)
		if err != nil {
			return "", false
		}
		return sealed.Data, true
	}
	return "", false
}
