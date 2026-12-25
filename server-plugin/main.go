// Matty's plugin for the Mattermost server. It sends the notifications the
// server decides on to the iPhones that have Matty, as docs/notifications.md
// describes.
package main

import (
	"context"
	"encoding/json"
	"hash/fnv"
	"net/http"
	"regexp"
	"sync"
	"time"

	"github.com/mattermost/mattermost/server/public/model"
	"github.com/mattermost/mattermost/server/public/plugin"
)

const (
	// Each user's notifications go through one of these lines, so that they
	// arrive in order.
	lines      = 8
	lineLength = 500
)

type job struct {
	user string
	push *model.PushNotification
}

type settings struct {
	AppleKey    string
	AppleKeyID  string
	AppleTeamID string
	AppID       string
}

// Plugin is what the Mattermost server talks to.
type Plugin struct {
	plugin.MattermostPlugin

	lines   [lines]chan job
	stop    context.CancelFunc
	running sync.WaitGroup

	mu         sync.Mutex
	configured bool
	settings   settings
	apple      *apple
	// Why no notification can be sent, or empty.
	problem    string
	stopAsking context.CancelFunc
}

func main() {
	plugin.ClientMain(&Plugin{})
}

// OnActivate starts the work.
func (p *Plugin) OnActivate() error {
	ctx, stop := context.WithCancel(context.Background())
	p.stop = stop
	for i := range p.lines {
		line := make(chan job, lineLength)
		p.lines[i] = line
		p.running.Go(func() {
			for {
				select {
				case <-ctx.Done():
					return
				case job := <-line:
					p.deliver(ctx, job)
				}
			}
		})
	}
	return nil
}

// OnDeactivate ends it. What was not sent yet is dropped.
func (p *Plugin) OnDeactivate() error {
	p.mu.Lock()
	if p.stopAsking != nil {
		p.stopAsking()
	}
	p.mu.Unlock()
	if p.stop != nil {
		p.stop()
	}
	p.running.Wait()
	return nil
}

// OnConfigurationChange takes the settings and tries them with Apple. The
// server calls it once before OnActivate, and then whenever any of the
// server's settings changes.
func (p *Plugin) OnConfigurationChange() error {
	var next settings
	if err := p.API.LoadPluginConfiguration(&next); err != nil {
		return err
	}
	p.mu.Lock()
	defer p.mu.Unlock()
	if p.configured && next == p.settings {
		return nil
	}
	p.configured = true
	if p.stopAsking != nil {
		p.stopAsking()
	}
	p.settings = next
	apple, err := newApple(next)
	p.apple = apple
	if err != nil {
		p.problem = err.Error()
		p.API.LogWarn("Matty cannot send notifications", "reason", p.problem)
		return nil
	}
	p.problem = "Apple has not answered yet"
	ctx, stop := context.WithCancel(context.Background())
	p.stopAsking = stop
	go p.ask(ctx, apple)
	return nil
}

// ask tries the settings with Apple until they work.
func (p *Plugin) ask(ctx context.Context, apple *apple) {
	for wait := 10 * time.Second; ; wait = min(2*wait, 10*time.Minute) {
		err := apple.try(ctx)
		p.mu.Lock()
		if ctx.Err() != nil {
			p.mu.Unlock()
			return
		}
		p.problem = ""
		if err != nil {
			p.problem = err.Error()
		}
		p.mu.Unlock()
		if err == nil {
			p.API.LogInfo("Matty can send notifications to iPhones")
			return
		}
		p.API.LogWarn("Matty cannot send notifications", "reason", err.Error())
		select {
		case <-ctx.Done():
			return
		case <-time.After(wait):
		}
	}
}

func (p *Plugin) current() (*apple, string) {
	p.mu.Lock()
	defer p.mu.Unlock()
	return p.apple, p.problem
}

// NotificationWillBePushed hears of each notification before the server sends
// it to the official apps, and lets it go on unchanged.
func (p *Plugin) NotificationWillBePushed(push *model.PushNotification, user string) (*model.PushNotification, string) {
	hash := fnv.New32a()
	_, _ = hash.Write([]byte(user))
	select {
	case p.lines[hash.Sum32()%lines] <- job{user, push}:
	default:
		// The official apps' notifications wait for this one to return.
		p.API.LogWarn("Matty dropped a notification, too many are waiting for Apple")
	}
	return nil, ""
}

// deliver sends a notification to each iPhone of the user.
func (p *Plugin) deliver(ctx context.Context, job job) {
	apple, _ := p.current()
	if apple == nil {
		return
	}
	devices, _, err := p.devices(job.user)
	if err != nil {
		p.API.LogError("Matty could not read a user's iPhones", "error", err.Error())
		return
	}
	var over []device
	for _, device := range devices {
		if ctx.Err() != nil {
			return
		}
		if !p.isSignedIn(job.user, device) {
			if device.isOld() {
				over = append(over, device)
			}
			continue
		}
		notification, ok := write(job.push, device)
		if !ok {
			return
		}
		switch err := apple.send(ctx, notification); err {
		case nil:
		case errGone:
			over = append(over, device)
		default:
			p.API.LogWarn("Matty could not send a notification", "error", err.Error())
		}
	}
	if len(over) > 0 {
		if err := p.forget(job.user, over); err != nil {
			p.API.LogError("Matty could not remove a user's iPhone", "error", err.Error())
		}
	}
}

// isSignedIn asks the server whether the device's session goes on.
func (p *Plugin) isSignedIn(user string, device device) bool {
	session, err := p.API.GetSession(device.Session)
	return err == nil && session != nil && session.UserId == user && !session.IsExpired()
}

var appleToken = regexp.MustCompile(`^[0-9a-fA-F]{64,200}$`)

// ServeHTTP answers the app, under /plugins/dev.karyalabs.matty/. The server
// sets the user's id, after checking the session.
func (p *Plugin) ServeHTTP(c *plugin.Context, w http.ResponseWriter, r *http.Request) {
	user := r.Header.Get("Mattermost-User-Id")
	if user == "" || c.SessionId == "" {
		answer(w, http.StatusUnauthorized, map[string]any{"message": "Not signed in."})
		return
	}
	switch r.Method + " " + r.URL.Path {
	case "GET /api/v1/status":
		_, problem := p.current()
		status := map[string]any{"ready": problem == ""}
		if problem != "" && p.API.HasPermissionTo(user, model.PermissionManageSystem) {
			status["problem"] = problem
		}
		answer(w, http.StatusOK, status)
	case "PUT /api/v1/device":
		var device device
		body := http.MaxBytesReader(w, r.Body, 4096)
		if json.NewDecoder(body).Decode(&device) != nil ||
			!appleToken.MatchString(device.Token) ||
			device.Account == "" || len(device.Account) > 200 {
			answer(w, http.StatusBadRequest, map[string]any{"message": "Not a device."})
			return
		}
		device.Session, device.Added = c.SessionId, model.GetMillis()
		if err := p.keep(user, device); err != nil {
			p.API.LogError("Matty could not keep a user's iPhone", "error", err.Error())
			answer(w, http.StatusInternalServerError, map[string]any{"message": "Could not keep the device."})
			return
		}
		answer(w, http.StatusOK, map[string]any{"status": "OK"})
	default:
		answer(w, http.StatusNotFound, map[string]any{"message": "Not found."})
	}
}

func answer(w http.ResponseWriter, status int, body map[string]any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(body)
}
