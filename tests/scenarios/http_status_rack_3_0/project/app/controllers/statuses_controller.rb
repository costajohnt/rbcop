# frozen_string_literal: true

class StatusesController < ApplicationController
  def create
    render json: {}, status: 422
  end

  def update
    head 413
  end

  def destroy
    render plain: 'gone', status: '510'
  end

  def show
    render plain: 'hint', status: :early_hints
  end
end
