# frozen_string_literal: true

RSpec.describe 'statuses' do
  it { expect(response).to have_http_status(:unprocessable_entity) }
  it { expect(response).to have_http_status(:unprocessable_content) }
  it { expect(response).to have_http_status(:payload_too_large) }
  it { expect(response).to have_http_status(:content_too_large) }
  it { expect(response).to have_http_status(:bandwidth_limit_exceeded) }
  it { expect(response).to have_http_status(422) }
  it { expect(response).to have_http_status('413') }
  it { expect(response).to have_http_status(306) }
  it { expect(response).to have_http_status(510) }
end
